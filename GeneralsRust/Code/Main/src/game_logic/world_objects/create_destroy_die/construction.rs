//! Ordinary Dozer scaffold birth through the same owned ThingFactory route.
use super::*;

#[derive(Clone, Copy)]
pub(crate) struct BuildSite<'a> {
    template: &'a str,
    position: Vec3,
    orientation: f32,
}

impl<'a> BuildSite<'a> {
    pub(crate) fn new(template: &'a str, position: Vec3, orientation: f32) -> Self {
        Self {
            template,
            position,
            orientation,
        }
    }
}

/// Only a new dozer order withdraws money. Rebuilds carry a builder but
/// skip prerequisite checks and start with RECONSTRUCTING already set.
enum Construction {
    Unassigned,
    Dozer {
        constructor: ObjectId,
        cost: Resources,
    },
    Rebuild {
        constructor: ObjectId,
    },
}

impl GameLogic {
    #[cfg(test)]
    /// Adapter for script/fixture callers with no builder or payment operation.
    pub fn create_object_under_construction(
        &mut self,
        template_name: &str,
        team: Team,
        position: Vec3,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        self.with_own_services_mut(|this| {
            let owner = this.unique_player_id_for_team(team);
            this.create_scaffold(
                BuildSite::new(template_name, position, 0.0),
                team,
                owner,
                Construction::Unassigned,
                |_, _| {},
                &mut Default::default(),
            )
        })
    }

    pub fn create_object_under_construction_for_player(
        &mut self,
        template_name: &str,
        owner_player_id: u32,
        position: Vec3,
        orientation: f32,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        self.with_own_services_mut(|this| {
            let Some(player) = this.roster.players.get(&owner_player_id) else {
                return Ok(None);
            };
            if player.team == Team::Neutral {
                return Ok(None);
            }
            this.create_scaffold(
                BuildSite::new(template_name, position, orientation),
                player.team,
                Some(owner_player_id),
                Construction::Unassigned,
                |_, _| {},
                &mut Default::default(),
            )
        })
    }

    #[cfg(test)]
    /// C++ DozerAIUpdate::construct: factory callbacks precede identities,
    /// withdrawal and placement. The caller admits the BUILD task afterwards.
    pub(crate) fn create_dozer_scaffold(
        &mut self,
        template_name: &str,
        owner_player_id: u32,
        constructor: ObjectId,
        position: Vec3,
        orientation: f32,
        cost: Resources,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        self.create_dozer_scaffold_with_effects(
            BuildSite::new(template_name, position, orientation),
            owner_player_id,
            constructor,
            cost,
            &mut Default::default(),
        )
    }

    pub(crate) fn create_dozer_scaffold_with_effects(
        &mut self,
        site: BuildSite<'_>,
        owner_player_id: u32,
        constructor: ObjectId,
        cost: Resources,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        if let Some(birth) = self
            .objects
            .get(&constructor)
            .map(|actor| std::sync::Arc::clone(&actor.display.visual_draw_identity_token))
        {
            self.dozer_record_construct_kind_owned(constructor, &birth, false)?;
        }
        let Some((owner, team)) = self.unit_owner_if_can_construct(constructor) else {
            return Ok(None);
        };
        if owner != owner_player_id
            || !self
                .roster
                .players
                .get(&owner)
                .is_some_and(|player| player.can_afford(&cost))
        {
            return Ok(None);
        }
        self.create_scaffold(
            site,
            team,
            Some(owner),
            Construction::Dozer { constructor, cost },
            |_, _| {},
            ui,
        )
    }

    fn create_rebuild_scaffold_observed(
        &mut self,
        site: BuildSite<'_>,
        team: Team,
        owner: Option<u32>,
        constructor: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        observer: impl FnMut(&GameLogic, ObjectId),
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        let Some(birth) = self
            .objects
            .get(&constructor)
            .map(|actor| std::sync::Arc::clone(&actor.display.visual_draw_identity_token))
        else {
            return Ok(None);
        };
        self.dozer_record_construct_kind_owned(constructor, &birth, true)?;
        if owner.is_none() {
            return Ok(None);
        } // CPP construct's owningPlayer sanity, after latch assignment
        let site = self.create_scaffold(
            site,
            team,
            owner,
            Construction::Rebuild { constructor },
            observer,
            effects,
        )?;
        if let Some(site) = site {
            self.dozer_admit_constructed_scaffold_owned(constructor, &birth, site)?;
        }
        Ok(site)
    }

    pub(in crate::game_logic) fn create_rebuild_scaffold_with_effects(
        &mut self,
        site: BuildSite<'_>,
        team: Team,
        owner: Option<u32>,
        constructor: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        self.create_rebuild_scaffold_observed(site, team, owner, constructor, effects, |_, _| {})
    }

    fn create_scaffold(
        &mut self,
        site: BuildSite<'_>,
        team: Team,
        owner_player_id: Option<u32>,
        construction: Construction,
        mut observe_factory: impl FnMut(&GameLogic, ObjectId),
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        let BuildSite {
            template: template_name,
            position,
            orientation,
        } = site;
        let (purpose, constructor) = match construction {
            Construction::Unassigned => (FactoryCreationPurpose::OrdinaryConstruction, None),
            Construction::Dozer { constructor, .. } => (
                FactoryCreationPurpose::OrdinaryConstruction,
                Some(constructor),
            ),
            Construction::Rebuild { constructor } => {
                (FactoryCreationPurpose::Reconstruction, Some(constructor))
            }
        };
        if owner_player_id.is_some_and(|player_id| {
            self.roster.players.get(&player_id).map(|player| player.team) != Some(team)
        }) {
            return Ok(None);
        }
        if purpose != FactoryCreationPurpose::Reconstruction {
            // C++ ProductionPrerequisite: leftover is_satisfied for every template.
            let prerequisites_ok = owner_player_id
                .map(|player_id| {
                    self.player_satisfies_build_prerequisites(player_id, template_name)
                })
                .unwrap_or_else(|| self.team_satisfies_build_prerequisites(team, template_name));
            if !prerequisites_ok {
                log::debug!(
                    "Blocked construction {} for team {:?} (Prerequisites residual)",
                    template_name,
                    team
                );
                return Ok(None);
            }
            // C++ MaxSimultaneousOfType=DeterminedBySuperweaponRestriction.
            let superweapon_ok = owner_player_id
                .map(|player_id| {
                    self.can_start_superweapon_building_for_player(player_id, template_name)
                })
                .unwrap_or_else(|| self.can_start_superweapon_building(team, template_name));
            if !superweapon_ok {
                log::debug!(
                    "Blocked superweapon construction {} for team {:?} (MaxSimultaneous residual)",
                    template_name,
                    team
                );
                return Ok(None);
            }
            // C++ Player::canBuildMoreOfType — numeric INI MaxSimultaneousOfType
            // (unique buildings / heroes) plus link-key rebuild holes.
            if !self.can_build_more_of_type(owner_player_id, team, template_name) {
                log::debug!(
                    "Blocked construction {} for team {:?} (MaxSimultaneousOfType)",
                    template_name,
                    team
                );
                return Ok(None);
            }
        }
        // ThingFactory runs onCreate on the authored body and initial complete
        // percentage, with UNDER_CONSTRUCTION already visible and no builder.
        let spawn = FactorySpawn::new(template_name, team, owner_player_id, Vec3::ZERO, purpose);
        let Some(id) = self.spawn_factory_object(spawn, None, ui)? else {
            return Ok(None);
        };
        observe_factory(self, id);
        if let Some(object) = self.objects.get_mut(&id) {
            object.work.producer_id = constructor;
            object.work.construction.builder_id = constructor;
        }
        if let (Some(player_id), Construction::Dozer { cost, .. }) = (owner_player_id, construction)
        {
            let Some(player) = self.roster.players.get_mut(&player_id) else {
                return Ok(None);
            };
            // Money::withdraw clamps if onCreate changed the available cash.
            // Power is activated on completion, not bought with the scaffold.
            player.withdraw_construction_money(cost.supplies, &mut self.events.economy_events);
        }
        if !self.set_owned_object_position_with_effects(id, position, self.timing.frame, ui) {
            return Ok(None);
        }
        {
            let Some(object) = self.objects.get_mut(&id) else { return Ok(None) };
            object.set_orientation_with_partition_owner(orientation, &mut self.partition_manager);
        }
        // DozerAIUpdate.cpp:1692-1702: flatten, snap, then path admission.
        self.flatten_and_snap_construction(id, ui);
        self.register_structure_path(id);
        // Player::onStructureCreated is intentionally empty in C++ (1628).
        // This is not the completion callback and must not activate power/score.
        if let Some(object) = self.objects.get_mut(&id) {
            object.work.construction.percent = 0.0;
            object.internal_change_health(1.0 - object.active_body_ledger.health.current);
            object.set_under_construction_model_conditions(false);
        }
        self.feedback.health_events.record_applied_heal(id, 1.0);

        Ok(Some(id))
    }
}

#[cfg(test)]
impl GameLogic {
    pub(in crate::game_logic) fn fixture_create_rebuild_scaffold_observing(
        &mut self,
        template: &str,
        team: Team,
        owner: Option<u32>,
        constructor: ObjectId,
        position: Vec3,
        observer: impl FnMut(&GameLogic, ObjectId),
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        self.create_rebuild_scaffold_observed(
            BuildSite::new(template, position, 0.),
            team,
            owner,
            constructor,
            &mut Default::default(),
            observer,
        )
    }
}

#[cfg(test)]
mod difficulty_owner_tests;
#[cfg(test)]
mod terrain_owner_tests;
#[cfg(test)]
mod tests;
