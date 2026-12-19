//! `ThingTemplate` identity, forking, overrides, prerequisites, resolution, and build cost/time.
use super::*;

impl ThingTemplate {
    /// Fork a receiving template graph while preserving shared inherited module data.
    pub(crate) fn fork_receiving_template(
        source: &Arc<Self>,
        templates: &mut HashMap<*const Self, (Arc<Self>, Arc<Self>)>,
        remap: &mut impl FnMut(&ModuleDataHandle) -> ModuleDataHandle,
    ) -> Arc<Self> {
        let key = Arc::as_ptr(source);
        if let Some((_, template)) = templates.get(&key) {
            return Arc::clone(template);
        }
        let mut fork = source.as_ref().clone();
        for info in [
            &mut fork.behavior_module_info,
            &mut fork.draw_module_info,
            &mut fork.client_update_module_info,
        ] {
            info.remap_data(remap);
        }
        fork.reskinned_from = source.reskinned_from.as_ref().map(|parent| {
            Self::fork_receiving_template(parent, templates, remap)
        });
        fork.next_thing_template = source.next_thing_template.as_ref().map(|next| {
            Self::fork_receiving_template(next, templates, remap)
        });
        let fork = Arc::new(fork);
        templates.insert(key, (Arc::clone(source), Arc::clone(&fork)));
        fork
    }

    // Setters (friend functions)
    pub fn set_template_id(&mut self, id: UnsignedShort) {
        self.template_id = id;
    }
    pub fn set_template_name(&mut self, name: AsciiString) {
        self.name_string = name;
    }
    pub fn get_next_template(&self) -> Option<Arc<ThingTemplate>> {
        match &self.detached_next {
            Some((owner, name)) => owner.upgrade().and_then(|owner| owner.find(name)),
            None => self.next_thing_template.clone(),
        }
    }
    pub fn set_next_template(&mut self, template: Option<Arc<ThingTemplate>>) {
        self.next_thing_template = template;
        self.detached_next = None;
    }
    pub(in super::super) fn set_detached_next(
        &mut self,
        owner: Weak<super::super::thing_factory::DetachedTemplateView>,
        name: AsciiString,
    ) {
        self.next_thing_template = None;
        self.detached_next = Some((owner, name));
    }

    /// Get the default radar priority level for this template.
    /// C++ Reference: ThingTemplate.h line 468 (getDefaultRadarPriority)
    pub fn get_radar_priority(&self) -> RadarPriorityType {
        self.radar_priority
    }

    // Utility methods
    pub fn copy_from(&mut self, other: &ThingTemplate) {
        // Preserve identity fields
        let id = self.template_id;
        let name = self.name_string.clone();
        let next = self.next_thing_template.clone();
        let detached_next = self.detached_next.clone();
        // A source's static data does not choose this destination's owner or
        // override capability (ThingTemplate.cpp:1195 preserves identity).
        let next_override = self.next_override.clone();
        let is_override = self.is_override;

        // Copy all data
        *self = other.clone();

        // Restore identity
        self.template_id = id;
        self.name_string = name;
        self.next_thing_template = next;
        self.detached_next = detached_next;
        self.next_override = next_override;
        self.is_override = is_override;
    }

    pub fn set_copied_from_default(&mut self) {
        self.armor_copied_from_default = true;
        self.weapons_copied_from_default = true;
        self.behavior_module_info.set_copied_from_default(true);
        self.draw_module_info.set_copied_from_default(true);
        self.client_update_module_info.set_copied_from_default(true);
    }

    pub fn set_reskinned_from(&mut self, template: Arc<ThingTemplate>) {
        debug_assert!(self.reskinned_from.is_none(), "should be None");
        self.reskinned_from = Some(template);
    }

    pub(in super::super) fn set_detached_reskin_parent(&mut self, parent: Arc<ThingTemplate>) {
        self.reskinned_from = Some(parent);
    }

    pub fn get_reskinned_from(&self) -> Option<&Arc<ThingTemplate>> {
        self.reskinned_from.as_ref()
    }

    /// C++ ThingTemplate::isEquivalentTo (ThingTemplate.cpp:1454).
    pub fn is_equivalent_to(&self, other: &ThingTemplate) -> bool {
        if std::ptr::eq(self, other) {
            return true;
        }

        if Self::same_final_override(self, other) {
            return true;
        }

        if let Some(from) = self.get_reskinned_from() {
            if std::ptr::eq(from.as_ref(), other) {
                return true;
            }
        }
        if let Some(from) = other.get_reskinned_from() {
            if std::ptr::eq(from.as_ref(), self) {
                return true;
            }
        }
        if let (Some(a), Some(b)) = (self.get_reskinned_from(), other.get_reskinned_from()) {
            if Arc::ptr_eq(a, b) {
                return true;
            }
        }

        let other_name = other.get_name();
        if self
            .get_build_variations()
            .iter()
            .any(|variation| variation.eq_ignore_ascii_case(other_name))
        {
            return true;
        }
        let self_name = self.get_name();
        if other
            .get_build_variations()
            .iter()
            .any(|variation| variation.eq_ignore_ascii_case(self_name))
        {
            return true;
        }
        false
    }

    fn same_final_override(a: &ThingTemplate, b: &ThingTemplate) -> bool {
        match (Self::final_override_arc(a), Self::final_override_arc(b)) {
            (None, None) => false,
            (Some(fa), Some(fb)) => Arc::ptr_eq(&fa, &fb),
            (Some(fa), None) => std::ptr::eq(fa.as_ref(), b),
            (None, Some(fb)) => std::ptr::eq(fb.as_ref(), a),
        }
    }

    fn final_override_arc(template: &ThingTemplate) -> Option<Arc<ThingTemplate>> {
        let mut current = template.get_next_override()?;
        loop {
            match current.get_next_override() {
                Some(next) => current = next,
                None => return Some(current),
            }
        }
    }

    /// Set buildable status.
    /// C++ Reference: ThingTemplate.h m_buildable
    pub fn set_buildable(&mut self, status: BuildableStatus) {
        self.buildable = status;
    }

    /// Set whether this thing is considered a prerequisite for other things.
    /// C++ Reference: ThingTemplate.h m_isPrerequisite
    pub fn set_is_prerequisite(&mut self, value: bool) {
        self.is_prerequisite = value;
    }

    /// Set whether this thing is forbidden.
    /// C++ Reference: ThingTemplate.h m_isForbidden
    pub fn set_is_forbidden(&mut self, value: bool) {
        self.is_forbidden = value;
    }

    /// Set build cost.
    /// C++ Reference: ThingTemplate.h m_buildCost
    pub fn set_build_cost(&mut self, cost: UnsignedShort) {
        self.build_cost = cost;
    }

    /// Set build time.
    /// C++ Reference: ThingTemplate.h m_buildTime
    pub fn set_build_time(&mut self, time: Real) {
        self.build_time = time;
    }

    /// Set refund value.
    /// C++ Reference: ThingTemplate.h m_refundValue
    pub fn set_refund_value(&mut self, value: UnsignedShort) {
        self.refund_value = value;
    }

    /// Set default owning side.
    /// C++ Reference: ThingTemplate.h m_defaultOwningSide
    pub fn set_default_owning_side(&mut self, side: AsciiString) {
        self.default_owning_side = side;
    }

    /// Set command set string.
    /// C++ Reference: ThingTemplate.h m_commandSetString
    pub fn set_command_set_string(&mut self, cmd_set: AsciiString) {
        self.command_set_string = cmd_set;
    }

    /// Set build completion type.
    /// C++ Reference: ThingTemplate.h m_buildCompletion
    pub fn set_build_completion(&mut self, completion: BuildCompletionType) {
        self.build_completion = completion;
    }

    /// Clear and set all prerequisites.
    /// C++ Reference: ThingTemplate.h m_prereqInfo
    pub fn set_prereq_info(&mut self, prereqs: Vec<ProductionPrerequisite>) {
        self.prereq_info = prereqs;
    }

    /// Add a prerequisite entry.
    /// C++ Reference: ThingTemplate::parsePrerequisites pushes into m_prereqInfo
    pub fn add_prereq(&mut self, prereq: ProductionPrerequisite) {
        self.prereq_info.push(prereq);
    }

    /// Parse the `Prerequisites` INI block and populate m_prereqInfo.
    ///
    /// C++ Reference: ThingTemplate::parsePrerequisites (ThingTemplate.cpp lines 635-651)
    ///
    /// INI format:
    /// ```ini
    /// Prerequisites
    ///   Object = Barracks WarFactory    ; each line creates one ProductionPrerequisite
    ///   Science = SCIENCE_BattleDrone   ; science prereq
    /// End
    /// ```
    ///
    /// Each line produces a separate `ProductionPrerequisite` entry in `m_prereqInfo`.
    /// Tokens on an `Object` line are OR'd together (the first has no flag,
    /// subsequent tokens get UNIT_OR_WITH_PREV).
    /// Player::canBuild requires ALL entries to be satisfied (AND logic).
    pub fn parse_prerequisites_block(&mut self, lines: &[String]) {
        self.prereq_info.clear();
        self.append_prerequisites_block(lines);
    }

    fn append_prerequisites_block(&mut self, lines: &[String]) {
        // Compatibility lookup has the historical warn/empty behavior and no Err.
        let _ = self.append_prerequisites_block_with_sciences(lines, None);
    }
    pub(super) fn append_prerequisites_block_with_sciences(
        &mut self,
        lines: &[String],
        sciences: Option<&crate::common::rts::science::ScienceNameFacts>,
    ) -> Result<(), String> {
        for line in lines {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }

            // Split on '=' to get key and value
            if let Some(eq_pos) = trimmed.find('=') {
                let key = trimmed[..eq_pos].trim();
                let value = trimmed[eq_pos + 1..].trim();

                if key.eq_ignore_ascii_case("Object") {
                    // C++ parsePrerequisiteUnit: each token is OR'd with previous
                    let mut prereq = ProductionPrerequisite::new();
                    let tokens: Vec<&str> = value.split_whitespace().collect();
                    if sciences.is_some() && tokens.is_empty() {
                        return Err("Receiving Object prerequisite requires a template name".into());
                    }
                    for (i, token) in tokens.iter().enumerate() {
                        prereq.add_unit_prereq(token.to_string(), i > 0);
                    }
                    self.prereq_info.push(prereq);
                } else if key.eq_ignore_ascii_case("Science") {
                    // C++ parsePrerequisiteScience: lookup science by name
                    let mut prereq = ProductionPrerequisite::new();
                    if let Some(sciences) = sciences {
                        let name = value
                            .split_whitespace()
                            .next()
                            .ok_or("Receiving Science prerequisite requires a science name")?;
                        let science = sciences.science(name).ok_or_else(|| {
                            format!("Unknown receiving science prerequisite '{name}'")
                        })?;
                        prereq.add_science_prereq(science);
                    } else if let Some(science_store) = get_science_store() {
                        let science_type = science_store.get_science_from_internal_name(value);
                        if science_type != SCIENCE_INVALID {
                            prereq.add_science_prereq(science_type);
                        } else {
                            #[cfg(any(debug_assertions, feature = "internal"))]
                            eprintln!("WARNING: could not find science prerequisite '{}'", value);
                        }
                    }
                    self.prereq_info.push(prereq);
                }
                // C++ only supports Object and Science in Prerequisites block
            }
        }
        Ok(())
    }

    pub fn validate(&self) {
        // Validation logic would go here
        self.validate_audio();

        if self.name_string == "DefaultThingTemplate" {
            return;
        }

        // Additional validation checks...
    }

    fn validate_audio(&self) {
        #[cfg(any(debug_assertions, feature = "internal"))]
        {
            // Audio validation would check if sounds exist in audio system
            for sound in &self.per_unit_sounds {
                if !sound.1.get_event_name().is_empty() && sound.1.get_event_name() != "NoSound" {
                    // Check if audio event is valid
                    // debug_assert!(TheAudio->isValidAudioEvent(&sound.1),
                    //              "Invalid UnitSpecificSound '{}' in Object '{}'",
                    //              sound.0, self.name_string);
                }
            }
        }
    }

    pub fn resolve_names(&mut self) {
        // Resolve prerequisite names
        for prereq in &mut self.prereq_info {
            prereq.resolve_names();
        }

        // C++ ThingTemplate.cpp:1254-1266: mark every template returned by
        // getAllPossibleBuildFacilityTemplates (capped at MAX_BF = 32) on the
        // shared master template.
        const MAX_BF: usize = 32;
        let mut facility_ids = Vec::new();
        for prereq in &self.prereq_info {
            for handle in prereq.get_all_possible_build_facility_templates(MAX_BF) {
                if let Ok(id) = u16::try_from(handle.value()) {
                    facility_ids.push(id);
                }
            }
        }
        if !facility_ids.is_empty() {
            if let Some(factory_guard) =
                crate::common::thing::thing_factory::try_get_thing_factory()
            {
                if let Some(factory) = factory_guard.as_ref() {
                    for id in facility_ids {
                        if id == self.template_id {
                            self.is_build_facility.set(true);
                        }
                        if let Some(template) = factory.find_by_template_id(id) {
                            template.mark_as_build_facility();
                            if let Some(mapped) =
                                factory.find_template(template.get_name().as_str(), false)
                            {
                                mapped.mark_as_build_facility();
                            }
                        }
                    }
                }
            }
        }

        // Mark build facilities (C++ ThingTemplate.cpp:1269-1272).
        if self.is_kind_of_mask(crate::common::system::kind_of::KindOfMask::COMMANDCENTER.bits()) {
            self.is_build_facility.set(true);
        }

        // C++ ThingTemplate::resolveNames: findImageByName THEN clear the name.
        if !self.selected_portrait_image_name.is_empty() {
            if let Some(collection) = get_mapped_image_collection() {
                if let Some(image) = collection
                    .read()
                    .find_image_by_name(self.selected_portrait_image_name.as_str())
                {
                    self.selected_portrait_image = Some(image.clone());
                }
            }
            self.selected_portrait_image_name.clear();
        }

        if !self.button_image_name.is_empty() {
            if let Some(collection) = get_mapped_image_collection() {
                if let Some(image) = collection
                    .read()
                    .find_image_by_name(self.button_image_name.as_str())
                {
                    self.button_image = Some(image.clone());
                }
            }
            self.button_image_name.clear();
        }
    }

    #[cfg(feature = "load_test_assets")]
    pub fn init_for_lta(&mut self, name: &AsciiString) {
        self.name_string = name.clone();

        // Extract LTA name from full path
        let name_str = name.as_str();
        if let Some(slash_pos) = name_str.find('/') {
            self.lta_name = AsciiString::from(&name_str[slash_pos + 1..]);
        } else {
            self.lta_name = name.clone();
        }

        // Initialize default modules for test assets
        self.behavior_module_info.clear();
        self.draw_module_info.clear();
        self.client_update_module_info.clear();

        // Add default modules
        // This would add DestroyDie, InactiveBody, W3DDefaultDraw, etc.

        self.armor_copied_from_default = false;
        self.weapons_copied_from_default = false;
        self.kindof = 0;
        self.asset_scale = 1.0;
        self.instance_scale_fuzziness = 0.0;
        self.display_name = UnicodeString::from(name.as_str());
        self.shadow_type = ShadowType::Volume;
        self.geometry_info = GeometryInfo::new(GeometryType::Sphere, false, 10.0, 10.0, 10.0);
    }

    #[cfg(feature = "load_test_assets")]
    pub fn get_lta_name(&self) -> &AsciiString {
        &self.lta_name
    }

    // Override-related methods
    pub fn is_override(&self) -> bool {
        self.is_override
    }

    pub fn mark_as_override(&mut self) {
        self.is_override = true;
    }

    pub fn get_final_override(template: &Arc<ThingTemplate>) -> Arc<ThingTemplate> {
        let mut current = template.clone();
        loop {
            let next = current.get_next_override();
            if let Some(next) = next {
                current = next;
            } else {
                return current;
            }
        }
    }

    pub fn get_next_override(&self) -> Option<Arc<ThingTemplate>> {
        match &self.next_override {
            TemplateOverrideLink::Frozen => None,
            TemplateOverrideLink::Compatibility(link) => link.read().clone(),
        }
    }

    pub fn set_next_override(&self, override_template: Option<Arc<ThingTemplate>>) {
        match &self.next_override {
            TemplateOverrideLink::Frozen => {
                panic!("immutable receiving template cannot mutate compatibility override links")
            }
            TemplateOverrideLink::Compatibility(link) => {
                *link.write() = override_template;
            }
        }
    }

    pub fn delete_overrides(&self) {
        self.set_next_override(None);
    }

    pub(in super::super) fn has_frozen_override_link(&self) -> bool {
        matches!(&self.next_override, TemplateOverrideLink::Frozen)
    }

    pub fn is_null_template(&self) -> bool {
        self.name_string.is_empty()
    }

    /// Calculate the cost to build this template for a given player.
    ///
    /// C++ Reference: ThingTemplate::calcCostToBuild (ThingTemplate.cpp lines 1508-1517)
    pub fn calc_cost_to_build(
        &self,
        player: Option<&dyn crate::common::thing::module::Thing>,
    ) -> i32 {
        let Some(player) = player else {
            return 0;
        };

        let base_cost = self.get_build_cost() as f32;
        let mut faction_modifier =
            1.0 + player.get_production_cost_change_percent(self.get_name().as_str());
        faction_modifier *= player.get_production_cost_change_based_on_kind_of(self.kindof as u64);
        let result = base_cost * faction_modifier * player.get_build_cost_handicap(self);
        result as i32
    }

    /// Calculate the time (in logic frames) to build this template for a given player.
    ///
    /// C++ Reference: ThingTemplate::calcTimeToBuild (ThingTemplate.cpp lines 1524-1576)
    ///
    pub fn calc_time_to_build(
        &self,
        player: Option<&dyn crate::common::thing::module::Thing>,
    ) -> i32 {
        let mut build_time = (self.get_build_time()
            * crate::common::game_common::LOGICFRAMES_PER_SECOND as f32)
            as i32;

        let Some(player) = player else {
            return build_time;
        };

        build_time = ((build_time as f32) * player.get_build_time_handicap(self)) as i32;

        let faction_modifier =
            1.0 + player.get_production_time_change_percent(self.get_name().as_str());
        build_time = ((build_time as f32) * faction_modifier) as i32;

        if player.builds_instantly_for_debug() {
            build_time = 1;
        }

        let globals = global_data::read();
        let energy_percent = player.get_energy_supply_ratio().min(1.0);
        let energy_short = (1.0 - energy_percent) * globals.low_energy_penalty_modifier;
        let mut penalty_rate = 1.0 - energy_short;
        penalty_rate = penalty_rate.max(globals.min_low_energy_production_speed);
        if energy_percent < 1.0 {
            penalty_rate = penalty_rate.min(globals.max_low_energy_production_speed);
        }
        let penalty_rate = if penalty_rate <= 0.0 {
            0.01
        } else {
            penalty_rate
        };
        build_time = ((build_time as f32) / penalty_rate) as i32;

        if self.get_build_completion() == BuildCompletionType::AppearsAtRallyPoint {
            let count = player.count_equivalent_build_facilities(self);
            let factory_multiplier = globals.multiple_factory;
            if factory_multiplier > 0.0 {
                for _ in 0..count.saturating_sub(1) {
                    build_time = ((build_time as f32) * factory_multiplier) as i32;
                }
            }
        }

        build_time
    }

    pub fn is_buildable_item(&self) -> bool {
        self.build_cost != 0
    }
}

impl Overridable for ThingTemplate {
    fn is_override(&self) -> bool {
        ThingTemplate::is_override(self)
    }

    fn delete_overrides(&self) {
        ThingTemplate::delete_overrides(self)
    }
}
