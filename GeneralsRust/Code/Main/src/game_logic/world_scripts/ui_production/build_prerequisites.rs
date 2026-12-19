//! Build prerequisites, superweapon/MaxSimultaneous caps, parking occupancy, and facility caches.
#![allow(unused_imports, non_snake_case)]
use super::*;

impl GameLogic {
    /// Count living/under-construction Superweapon-link-key objects for a team residual.
    pub fn count_superweapon_link_key_owned(&self, team: Team) -> u32 {
        self.objects
            .registered_values()
            .filter(|o| {
                o.team == team
                    && o.is_alive()
                    && o.thing().template.has_superweapon_restriction_link_key()
            })
            .count() as u32
    }

    /// Player-scoped counterpart of the Superweapon restriction. Faction is
    /// still used to identify the template, but each skirmish slot has its own
    /// quota and must not consume a same-faction opponent's allowance.
    pub fn count_superweapon_link_key_owned_by_player(&self, player_id: u32) -> u32 {
        self.objects
            .registered_values()
            .filter(|obj| {
                obj.owner_player_id == Some(player_id)
                    && obj.is_alive()
                    && obj.thing().template.has_superweapon_restriction_link_key()
            })
            .count() as u32
    }

    /// Resolved C++ `MaxSimultaneousLinkKey` for a template: the authored INI
    /// key, else the static retail identity residual — PUC / Nuke / Scud all
    /// author `MaxSimultaneousLinkKey = Superweapon` in retail Object INI, so
    /// templates the live catalog carries without the row still group under
    /// the one link key (C++ Player.cpp:2835 counts by that key).
    fn superweapon_link_key_for_template(&self, template_name: &str) -> Option<String> {
        if let Some(key) = self
            .templates
            .get(template_name)
            .and_then(|template| template.max_simultaneous_link_key.clone())
        {
            return Some(key);
        }
        crate::game_logic::host_superweapon_kindof::is_superweapon_link_key_template(template_name)
            .then(|| crate::game_logic::host_superweapon_kindof::SUPERWEAPON_LINK_KEY.to_string())
    }

    fn count_superweapon_link_key_owned_for_template(
        &self,
        team: Team,
        requested_template: &str,
    ) -> u32 {
        let Some(link_key) = self.superweapon_link_key_for_template(requested_template) else {
            return 0;
        };
        self.objects
            .registered_values()
            .filter(|obj| {
                obj.team == team
                    && obj.is_alive()
                    && self
                        .superweapon_link_key_for_template(&obj.template_name)
                        .is_some_and(|candidate| candidate.eq_ignore_ascii_case(&link_key))
            })
            .count() as u32
    }

    fn count_superweapon_link_key_owned_by_player_for_template(
        &self,
        player_id: u32,
        requested_template: &str,
    ) -> u32 {
        let Some(link_key) = self.superweapon_link_key_for_template(requested_template) else {
            return 0;
        };
        self.objects
            .registered_values()
            .filter(|obj| {
                obj.owner_player_id == Some(player_id)
                    && obj.is_alive()
                    && self
                        .superweapon_link_key_for_template(&obj.template_name)
                        .is_some_and(|candidate| candidate.eq_ignore_ascii_case(&link_key))
            })
            .count() as u32
    }

    /// Living constructed template names owned by a team residual (prereq scan).
    pub fn team_owned_constructed_templates(&self, team: Team) -> Vec<String> {
        let mut names = Vec::new();
        for obj in self.objects.registered_values() {
            if obj.team == team && obj.is_alive() && obj.is_constructed() {
                names.push(obj.template_name.clone());
            }
        }
        names
    }

    /// Constructed template scan for a controlling player rather than a
    /// faction. This is the prerequisite source used by player-issued builds
    /// and production queues.
    pub fn player_owned_constructed_templates(&self, player_id: u32) -> Vec<String> {
        self.objects
            .registered_values()
            .filter(|obj| {
                obj.owner_player_id == Some(player_id) && obj.is_alive() && obj.is_constructed()
            })
            .map(|obj| obj.template_name.clone())
            .collect()
    }

    /// C++ `Player::canBuild` walks leftover `getNthPrereq(i)->isSatisfied`
    /// for every template. Empty leftover/live prereq lists are satisfied.
    pub fn team_satisfies_build_prerequisites(&self, team: Team, template_name: &str) -> bool {
        let player_id = self.get_player_by_team(team).map(|player| player.id);
        self.leftover_prereqs_satisfied(template_name, player_id, Some(team))
    }

    #[cfg(gpui_menu_native)]
    pub(crate) fn planned_cameo(&self, name: &str) -> Option<String> {
        let template = self.receiving_module_content.as_ref()?.admitted_template(name)?;
        let image = template.button_image_name();
        (!image.is_empty()).then(|| image.to_owned())
    }

    /// C++ player-owned prerequisite scan for a known controlling player.
    pub fn player_satisfies_build_prerequisites(
        &self,
        player_id: u32,
        template_name: &str,
    ) -> bool {
        self.leftover_prereqs_satisfied(template_name, Some(player_id), None)
    }

    fn leftover_prereqs_satisfied(
        &self,
        template_name: &str,
        player_id: Option<u32>,
        team: Option<Team>,
    ) -> bool {
        // C++ Player::canBuild asks THIS world's ThingFactory::findTemplate.
        // Once receiving content is admitted, the world's template and its
        // own handle catalog are authoritative; a process/scoped factory
        // uses a different template-ID space and must not be consulted.
        if let (Some(_), Some(template)) = (
            self.receiving_module_content.as_ref(),
            self.templates.get(template_name),
        ) {
            let player = match player_id {
                Some(id) => self.get_player(id),
                None => team.and_then(|team| self.get_player_by_team(team)),
            };
            return player.is_some_and(|player| template.prerequisites_satisfied(self, player));
        }
        let prereqs =
            leftover_or_live_production_prereqs(template_name, self.templates.get(template_name));
        for prereq in &prereqs {
            if !prereq.is_satisfied_with_counter(
                |science| self.host_player_has_prereq_science(player_id, team, science),
                |handles, ignore_dead, counts| {
                    self.count_prereq_objects(
                        player_id,
                        team,
                        handles,
                        ignore_dead,
                        counts,
                        prereq,
                    );
                },
            ) {
                return false;
            }
        }
        true
    }

    pub(super) fn host_player_has_prereq_science(
        &self,
        player_id: Option<u32>,
        team: Option<Team>,
        science: game_engine::common::rts::ScienceType,
    ) -> bool {
        use game_engine::common::rts::SCIENCE_INVALID;
        if science == SCIENCE_INVALID {
            return true;
        }
        let player = match player_id {
            Some(id) => self.get_player(id),
            None => team.and_then(|team| self.get_player_by_team(team)),
        };
        let Some(player) = player else {
            return false;
        };
        let Some(name) = self
            .receiving_module_content
            .as_ref()
            .and_then(|content| content.science_name(science))
        else {
            return false;
        };
        player.unlocked_sciences.iter().any(|owned| {
            owned.eq_ignore_ascii_case(name)
                || owned.eq_ignore_ascii_case(&format!("SCIENCE_{name}"))
                || name.eq_ignore_ascii_case(&format!("SCIENCE_{owned}"))
        })
    }

    fn count_prereq_objects(
        &self,
        player_id: Option<u32>,
        team: Option<Team>,
        handles: &[game_engine::common::rts::ThingTemplateHandle],
        ignore_dead: bool,
        counts: &mut [i32],
        prereq: &game_engine::common::rts::ProductionPrerequisite,
    ) {
        let units = prereq.get_unit_prereqs();
        for (i, handle) in handles.iter().enumerate() {
            if i >= counts.len() {
                break;
            }
            let required = leftover_template_name_for_handle(*handle)
                .or_else(|| {
                    units
                        .get(i)
                        .and_then(|rec| (!rec.name.is_empty()).then(|| rec.name.clone()))
                })
                .unwrap_or_default();
            if required.is_empty() {
                counts[i] = 0;
                continue;
            }
            counts[i] = self
                .objects
                .registered_values()
                .filter(|obj| {
                    let owned = match player_id {
                        Some(id) => obj.owner_player_id == Some(id),
                        None => team.is_some_and(|team| obj.team == team),
                    };
                    owned
                        && obj.is_constructed()
                        && (!ignore_dead || obj.is_alive())
                        && object_matches_prereq_template(obj, &required)
                })
                .count() as i32;
        }
    }

    /// C++ MaxSimultaneousOfType Superweapon residual gate.
    pub fn can_start_superweapon_building(&self, team: Team, template_name: &str) -> bool {
        use crate::game_logic::host_superweapon_kindof::superweapon_max_simultaneous_allowed;
        let Some(template) = self.templates.get(template_name) else {
            return true;
        };
        // Retail PUC/Nuke/Scud Object INI author
        // MaxSimultaneousOfType = DeterminedBySuperweaponRestriction with
        // MaxSimultaneousLinkKey "Superweapon"; the static retail identity
        // residual covers templates the live catalog authored without it.
        if !template.has_superweapon_restriction_link_key()
            && !crate::game_logic::host_superweapon_kindof::is_superweapon_link_key_template(
                template_name,
            )
        {
            return true;
        }
        let Some(max) =
            superweapon_max_simultaneous_allowed(self.skirmish_rules.limit_superweapons)
        else {
            return true;
        };
        self.count_superweapon_link_key_owned_for_template(team, template_name) < max
    }

    /// Player-scoped superweapon restriction used where a command has exact
    /// controlling-player provenance.
    pub fn can_start_superweapon_building_for_player(
        &self,
        player_id: u32,
        template_name: &str,
    ) -> bool {
        use crate::game_logic::host_superweapon_kindof::superweapon_max_simultaneous_allowed;
        let Some(template) = self.templates.get(template_name) else {
            return true;
        };
        // Retail PUC/Nuke/Scud Object INI author
        // MaxSimultaneousOfType = DeterminedBySuperweaponRestriction with
        // MaxSimultaneousLinkKey "Superweapon"; the static retail identity
        // residual covers templates the live catalog authored without it.
        if !template.has_superweapon_restriction_link_key()
            && !crate::game_logic::host_superweapon_kindof::is_superweapon_link_key_template(
                template_name,
            )
        {
            return true;
        }
        let Some(max) =
            superweapon_max_simultaneous_allowed(self.skirmish_rules.limit_superweapons)
        else {
            return true;
        };
        self.count_superweapon_link_key_owned_by_player_for_template(player_id, template_name) < max
    }

    /// Enqueue unit production on a building if permitted.

    /// Living units of template for a team + queued production of that template residual.
    pub fn count_team_units_of_template_owned_or_queued(
        &self,
        team: Team,
        template_name: &str,
    ) -> u32 {
        let mut n = 0u32;
        for obj in self.objects.registered_values() {
            if obj.team != team || !obj.is_alive() {
                continue;
            }
            if obj.template_name.eq_ignore_ascii_case(template_name) {
                n = n.saturating_add(1);
            }
            // Queued production residual.
            if let Some(b) = obj.building_data.as_ref() {
                for item in &b.production_queue {
                    if item.template_name.eq_ignore_ascii_case(template_name) {
                        n = n.saturating_add(1);
                    }
                }
            }
        }
        n
    }

    /// Player-scoped MaxSimultaneous count, including that player's queues.
    pub fn count_player_units_of_template_owned_or_queued(
        &self,
        player_id: u32,
        template_name: &str,
    ) -> u32 {
        let mut count = 0u32;
        for obj in self.objects.registered_values() {
            if obj.owner_player_id != Some(player_id) || !obj.is_alive() {
                continue;
            }
            if obj.template_name.eq_ignore_ascii_case(template_name) {
                count = count.saturating_add(1);
            }
            if let Some(building) = obj.building_data.as_ref() {
                for item in &building.production_queue {
                    if item.template_name.eq_ignore_ascii_case(template_name) {
                        count = count.saturating_add(1);
                    }
                }
            }
        }
        count
    }

    /// C++ `ThingTemplate::getMaxSimultaneousOfType` with live SW restriction.
    pub fn template_max_simultaneous_of_type(&self, template: &ThingTemplate) -> u32 {
        let restriction = if self.skirmish_rules.limit_superweapons {
            crate::game_logic::host_superweapon_kindof::SUPERWEAPON_MAX_SIMULTANEOUS_WHEN_LIMITED
        } else {
            0
        };
        template.get_max_simultaneous_of_type(restriction)
    }

    fn object_counts_toward_max_simultaneous(
        &self,
        obj: &crate::game_logic::Object,
        wanted: &ThingTemplate,
        wanted_name: &str,
    ) -> bool {
        if obj.template_name.eq_ignore_ascii_case(wanted_name) {
            return true;
        }
        let candidate = self
            .templates
            .get(&obj.template_name)
            .unwrap_or(&obj.thing().template);
        candidate.counts_toward_max_simultaneous_of(wanted)
    }

    /// C++ `countExisting` living match: equivalent name or shared link key.
    /// Factory queues count only for non-`KINDOF_STRUCTURE` (Player.cpp:2865-2872).
    /// `countUnitTypeInQueue` is exact production-template identity.
    pub fn count_player_units_matching_max_simultaneous(
        &self,
        player_id: u32,
        template_name: &str,
    ) -> u32 {
        let Some(wanted) = self.templates.get(template_name) else {
            return self.count_player_units_of_template_owned_or_queued(player_id, template_name);
        };
        let check_queue = !wanted.is_kind_of(KindOf::Structure);
        let mut count = 0u32;
        for obj in self.objects.registered_values() {
            if obj.owner_player_id != Some(player_id) || !obj.is_alive() {
                continue;
            }
            if self.object_counts_toward_max_simultaneous(obj, wanted, template_name) {
                count = count.saturating_add(1);
            }
            if check_queue {
                if let Some(building) = obj.building_data.as_ref() {
                    for item in &building.production_queue {
                        if item.template_name.eq_ignore_ascii_case(template_name) {
                            count = count.saturating_add(1);
                        }
                    }
                }
            }
        }
        count
    }

    pub fn count_team_units_matching_max_simultaneous(
        &self,
        team: Team,
        template_name: &str,
    ) -> u32 {
        let Some(wanted) = self.templates.get(template_name) else {
            return self.count_team_units_of_template_owned_or_queued(team, template_name);
        };
        let check_queue = !wanted.is_kind_of(KindOf::Structure);
        let mut count = 0u32;
        for obj in self.objects.registered_values() {
            if obj.team != team || !obj.is_alive() {
                continue;
            }
            if self.object_counts_toward_max_simultaneous(obj, wanted, template_name) {
                count = count.saturating_add(1);
            }
            if check_queue {
                if let Some(building) = obj.building_data.as_ref() {
                    for item in &building.production_queue {
                        if item.template_name.eq_ignore_ascii_case(template_name) {
                            count = count.saturating_add(1);
                        }
                    }
                }
            }
        }
        count
    }

    /// C++ `Player::canBuildMoreOfType` (Player.cpp:2853-2876).
    pub fn can_build_more_of_type(
        &self,
        player_id: Option<u32>,
        team: Team,
        template_name: &str,
    ) -> bool {
        let Some(template) = self.templates.get(template_name) else {
            return true;
        };
        let max = self.template_max_simultaneous_of_type(template);
        if max == 0 {
            return true;
        }
        let count = match player_id {
            Some(id) => self.count_player_units_matching_max_simultaneous(id, template_name),
            None => self.count_team_units_matching_max_simultaneous(team, template_name),
        };
        count < max
    }

    /// C++ `ParkingPlaceBehavior` occupancy plus queued non-helipad aircraft.
    ///
    /// Only authored parking stalls and eligible queue items use capacity.
    pub fn airfield_parking_occupied_or_queued(&self, airfield_id: ObjectId) -> u32 {
        let Some(capacity) = self.airfield_parking_capacity(airfield_id) else {
            // An FSAirfield without parsed ParkingPlaceBehavior data cannot
            // safely answer C++ `hasAvailableSpaceFor`; callers fail closed.
            return u32::MAX;
        };
        let Some(airfield) = self.objects.get(&airfield_id) else {
            return u32::MAX;
        };

        let occupied = self
            .airfield_parking_spaces
            .stalls(airfield_id)
            .into_iter()
            .flatten()
            .take(capacity)
            .filter_map(|slot| slot.object_id)
            .filter(|id| {
                self.objects.get(id).is_some_and(|object| {
                    object.is_alive()
                        && (object.is_kind_of(KindOf::Aircraft)
                            || object.object_type == ObjectType::Aircraft)
                        && object.producer_id == Some(airfield_id)
                })
            })
            .count() as u32;

        let mut queued = 0u32;
        if let Some(building) = airfield.building_data.as_ref() {
            for item in &building.production_queue {
                let Some(template) = self.templates.get(&item.template_name) else {
                    // C++ needs the actual ThingTemplate to decide whether
                    // `shouldReserveDoorWhenQueued` applies.  Do not guess
                    // from a name and accidentally overbook a parking slot.
                    return u32::MAX;
                };
                if template.is_kind_of(KindOf::Aircraft)
                    && !Self::template_is_produced_at_helipad(template)
                {
                    queued = queued.saturating_add(1);
                }
            }
        }
        occupied.saturating_add(queued)
    }

    /// C++ team membership: is `object` on one of `player_id`'s team
    /// prototypes? Objects carry their controlling player; an object without
    /// one belongs to its faction's player only when that player is unique,
    /// so same-faction players never pool their objects.
    pub(crate) fn object_owned_by_player(&self, object: &Object, player_id: u32) -> bool {
        match object.owner_player_id {
            Some(owner) => owner == player_id,
            None => {
                let mut same_faction = self
                    .players
                    .values()
                    .filter(|player| player.team == object.team);
                match (same_faction.next(), same_faction.next()) {
                    (Some(player), None) => player.id == player_id,
                    _ => false,
                }
            }
        }
    }

    /// Lower-cased names of templates for which C++ `ThingTemplate::isBuildFacility`
    /// is true: command centers, plus every template in the first OR-group of
    /// another template's unit prerequisites (`ThingTemplate::resolveNames`,
    /// ThingTemplate.cpp:1253-1272 via
    /// `ProductionPrerequisite::getAllPossibleBuildFacilityTemplates`).
    pub fn invalidate_build_facility_template_names_cache(&self) {
        *self.build_facility_template_names_cache.borrow_mut() = None;
        *self.fx_template_drawings_cache.borrow_mut() = None;
        *self.known_template_names_cache.borrow_mut() = None;
        *self.template_alias_names_cache.borrow_mut() = None;
    }

    /// Sorted template names (first 512) frozen into every PresentationFrame.
    /// Rebuilt only when the template set changes, not per presentation update.
    pub(crate) fn presentation_known_template_names(&self) -> std::sync::Arc<Vec<String>> {
        if let Some((count, names)) = self.known_template_names_cache.borrow().as_ref() {
            if *count == self.templates.len() {
                return std::sync::Arc::clone(names);
            }
        }
        let mut names: Vec<String> = self.templates.keys().cloned().collect();
        names.sort();
        names.truncate(512);
        let names = std::sync::Arc::new(names);
        *self.known_template_names_cache.borrow_mut() =
            Some((self.templates.len(), std::sync::Arc::clone(&names)));
        names
    }

    pub fn build_facility_template_names(&self) -> std::sync::Arc<std::collections::HashSet<String>> {
        if let Some(cached) = self.build_facility_template_names_cache.borrow().as_ref() {
            return std::sync::Arc::clone(cached);
        }
        let names = std::sync::Arc::new(self.compute_build_facility_template_names());
        *self.build_facility_template_names_cache.borrow_mut() = Some(std::sync::Arc::clone(&names));
        names
    }

    fn compute_build_facility_template_names(&self) -> std::collections::HashSet<String> {
        const MAX_BF: usize = 32;
        let mut names = std::collections::HashSet::new();
        // Resolve the existing legacy factory's linked list once per census,
        // rather than walking it once for every prerequisite. Keep the first
        // template for duplicate IDs, matching find_by_template_id.
        let mut template_names_by_id = None;
        for template in self.templates.values() {
            if template.kind_of.contains(&KindOf::CommandCenter) {
                names.insert(template.name.to_ascii_lowercase());
            }
            for prereq in &template.production_prerequisites {
                for (i, rec) in prereq.get_unit_prereqs().iter().enumerate() {
                    // C++ stops at the first record not OR'd with its predecessor.
                    if (i > 0 && !rec.flags.has_or_with_prev()) || i >= MAX_BF {
                        break;
                    }
                    let name = rec
                        .unit
                        .and_then(|handle| {
                            if let Some(name) =
                                template.prerequisite_definitions.template_name(handle)
                            {
                                return Some(name.to_owned());
                            }
                            if !handle.is_valid() {
                                return None;
                            }
                            let id = u16::try_from(handle.value()).ok()?;
                            let names = template_names_by_id.get_or_insert_with(|| {
                                let guard =
                                    game_engine::common::thing::thing_factory::try_get_thing_factory()?;
                                let factory = guard.as_ref()?;
                                let mut names = std::collections::HashMap::new();
                                let mut current = factory.first_template().cloned();
                                while let Some(template) = current {
                                    names
                                        .entry(template.get_template_id())
                                        .or_insert_with(|| template.get_name().to_string());
                                    current = template.get_next_template();
                                }
                                Some(names)
                            });
                            match names {
                                Some(names) => names.get(&id).cloned(),
                                None => leftover_template_name_for_handle(handle),
                            }
                        })
                        .or_else(|| (!rec.name.is_empty()).then(|| rec.name.clone()));
                    if let Some(name) = name {
                        names.insert(name.to_ascii_lowercase());
                    }
                }
            }
        }
        names
    }
}

pub(super) fn leftover_kindof_bits(template_name: &str) -> u128 {
    leftover_thing_template(template_name)
        .map(|tmpl| tmpl.get_kindof_bits())
        .unwrap_or(0)
}

pub(super) fn leftover_has_ai_update(template_name: &str) -> Option<bool> {
    let tmpl = leftover_thing_template(template_name)?;
    Some(tmpl.get_behavior_module_info().iter().any(|entry| {
        let name = entry.name.as_str();
        name.eq_ignore_ascii_case("AIUpdateInterface")
            || name.eq_ignore_ascii_case("AIUpdate")
            || name.to_ascii_lowercase().ends_with("aiupdate")
    }))
}

fn leftover_thing_template(
    name: &str,
) -> Option<std::sync::Arc<game_engine::common::thing::thing_template::ThingTemplate>> {
    let guard = game_engine::common::thing::thing_factory::try_get_thing_factory()?;
    let factory = guard.as_ref()?;
    factory.find_effective_template(name)
}

fn leftover_or_live_production_prereqs(
    template_name: &str,
    live: Option<&ThingTemplate>,
) -> Vec<game_engine::common::rts::ProductionPrerequisite> {
    if let Some(tmpl) = leftover_thing_template(template_name) {
        return tmpl.get_prereqs().to_vec();
    }
    if let Some(template) = live {
        if !template.production_prerequisites.is_empty() {
            return template.production_prerequisites.clone();
        }
    }
    // C++ FactionBuilding.ini / Science-authored `Prerequisites` residual:
    // retail superweapon + tech-building chains carried by the static sample
    // table apply when neither the leftover factory nor the live template
    // authored Prerequisites (C++ Player::canBuild →
    // ProductionPrerequisite::isSatisfied).
    if let Some(row) = crate::game_logic::host_production_buildable_command_residual::prereq_row_for_template_residual(template_name)
    {
        let mut prereq = game_engine::common::rts::ProductionPrerequisite::new();
        for (index, required) in row.prereq_objects.iter().enumerate() {
            // or_chain: every entry after the first is OR-with-previous
            // (C++ ProductionPrerequisite UNIT_OR_WITH_PREV flag).
            prereq.add_unit_prereq((*required).to_string(), row.or_chain && index > 0);
        }
        return vec![prereq];
    }
    Vec::new()
}

fn leftover_template_name_for_handle(
    handle: game_engine::common::rts::ThingTemplateHandle,
) -> Option<String> {
    if !handle.is_valid() {
        return None;
    }
    let id = u16::try_from(handle.value()).ok()?;
    let guard = game_engine::common::thing::thing_factory::try_get_thing_factory()?;
    let factory = guard.as_ref()?;
    Some(factory.find_by_template_id(id)?.get_name().to_string())
}

fn object_matches_prereq_template(obj: &Object, required: &str) -> bool {
    if obj.template_name.eq_ignore_ascii_case(required) {
        return true;
    }
    let Some(owned) = leftover_thing_template(&obj.template_name) else {
        return false;
    };
    let Some(wanted) = leftover_thing_template(required) else {
        return false;
    };
    owned.is_equivalent_to(wanted.as_ref())
}
