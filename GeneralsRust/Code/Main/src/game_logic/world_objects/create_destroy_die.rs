//! Host objects `impl GameLogic` — `create_destroy_die`.
//! create/destroy, mark_object_for_destruction, die, dam. Child of `world_objects` (itself a child of `game_logic.rs`).
#![allow(unused_imports, non_snake_case)]
use super::super::*;
use generals_sim::object::spawn_behavior::SpawnBehaviorDefinition;
use generals_sim::object::spawn_point_production_exit::{
    MAX_SPAWN_POINTS, MODULE_NAME as SPAWN_POINT_PRODUCTION_EXIT_MODULE,
    SpawnPointProductionExitModuleData,
};
use glam::Mat4;

/// Object ID plus its draw generation and world epoch. A callback can reuse the ID.
type FactoryBirth = (ObjectId, (u64, u64));
type FactoryResult = Result<Option<FactoryBirth>, CheckedFactoryError>;

pub(crate) struct CheckedFactoryError {
    pub(crate) error: generals_sim::GameLogicError,
    pub(crate) committed: Option<FactoryBirth>,
}

impl From<generals_sim::GameLogicError> for CheckedFactoryError {
    fn from(error: generals_sim::GameLogicError) -> Self {
        Self {
            error,
            committed: None,
        }
    }
}

/// An exact Team instance. Reinforcements defer activation while assembling.
#[derive(Clone, Copy)]
pub(crate) struct SpawnTeam<'a> {
    name: &'a str,
    id: u32,
    activate: bool,
}

impl<'a> SpawnTeam<'a> {
    pub(crate) fn active(name: &'a str, id: u32) -> Self {
        Self {
            name,
            id,
            activate: true,
        }
    }

    pub(crate) fn pending(name: &'a str, id: u32) -> Self {
        Self {
            name,
            id,
            activate: false,
        }
    }
}

/// Inputs to ThingFactory::newObject, distinct from the actor after its
/// controller has been resolved (e.g. a dead player redirects to neutral).
#[derive(Clone, Copy)]
pub(in crate::game_logic) struct FactorySpawn<'a> {
    template_name: &'a str,
    team: Team,
    owner_player_id: Option<u32>,
    position: Vec3,
    creation_purpose: FactoryCreationPurpose,
    initial_team: Option<SpawnTeam<'a>>,
}

impl<'a> FactorySpawn<'a> {
    fn new(
        template_name: &'a str,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        creation_purpose: FactoryCreationPurpose,
    ) -> Self {
        Self {
            template_name,
            team,
            owner_player_id,
            position,
            creation_purpose,
            initial_team: None,
        }
    }

    pub(in crate::game_logic) fn on_exact_team(
        template: &'a str,
        faction: Team,
        controller: Option<u32>,
        team_name: &'a str,
        team_id: u32,
        position: Vec3,
    ) -> Self {
        Self {
            initial_team: Some(SpawnTeam::active(team_name, team_id)),
            ..Self::new(
                template,
                faction,
                controller,
                position,
                FactoryCreationPurpose::AtCreation,
            )
        }
    }
}

#[cfg(test)]
#[path = "create_destroy_die/incoming_death_owner_tests.rs"]
mod incoming_death_owner_tests;

#[cfg(test)]
#[path = "create_destroy_die/assisted_targeting_admission_tests.rs"]
mod assisted_targeting_admission_tests;
#[cfg(test)]
#[path = "create_destroy_die/checked_factory_tests.rs"]
mod checked_factory_tests;
mod construction;
pub(crate) use construction::BuildSite;
mod create_modules;
mod death;
mod factory_constructor;
mod factory_entries;
pub(in crate::game_logic) use factory_entries::TeamPlacement;
mod factory_init;
#[cfg(test)]
mod factory_weapon_tests;
mod factory_modules;
mod factory_pipeline;
mod grant_upgrade;
#[cfg(test)]
#[path = "create_destroy_die/mine_typed_admission_tests.rs"]
mod mine_typed_admission_tests;
mod pristine_bones;
mod spawn_behavior;
mod spawn_scheduler;
mod spawn_scheduler_garrison;
mod spawn_scheduler_open_contain;

use spawn_behavior::authored_template_spawn_point_bone_name;

#[derive(Clone, Copy, PartialEq)]
enum FactoryCreationPurpose {
    AtCreation,
    SkirmishStarter { built_structure: bool },
    MapPlacement,
    TerrainBridge,
    Replacement(Mat4),
    SpawnBehavior,
    ProductionExit,
    InstantLineBuild,
    OrdinaryConstruction,
    Reconstruction,
}

/// Zero the continuous-fire ramp state when a template re-seeds base weapons.
fn reset_continuous_fire_state(object: &mut Object) {
    object.armament.discharge.continuous_fire_level = 0;
    object.armament.discharge.continuous_fire_coast_until_frame = 0;
}

impl GameLogic {
    /// Create a new object for an unambiguous faction owner.  Callers that
    /// know the controlling player (map records, commands, and producers)
    /// must use `create_object_for_player` instead.
    pub fn create_object(
        &mut self,
        template_name: &str,
        team: Team,
        position: Vec3,
    ) -> Option<ObjectId> {
        self.create_object_with_script_effects(
            template_name,
            team,
            position,
            None,
            &mut Default::default(),
        )
    }

    pub(crate) fn create_object_with_script_effects(
        &mut self,
        template_name: &str,
        team: Team,
        position: Vec3,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        // Independent callers retain the existing nonfallible surface until their
        // operation boundary is migrated; the selected factory never uses this adapter.
        self.create_object_with_script_effects_checked(
            template_name,
            team,
            position,
            interpreter,
            ui,
        )
        .unwrap_or_else(|error| {
            log::error!("{error}");
            None
        })
    }

    pub(crate) fn create_object_with_script_effects_checked(
        &mut self,
        template_name: &str,
        team: Team,
        position: Vec3,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        self.with_own_services_mut(|this| {
            let owner_player_id = this.unique_player_id_for_team(team);
            let Some(id) = this.spawn_factory_object(
                FactorySpawn::new(
                    template_name,
                    team,
                    owner_player_id,
                    position,
                    FactoryCreationPurpose::AtCreation,
                ),
                interpreter,
                ui,
            )?
            else {
                return Ok(None);
            };
            this.apply_cash_bounty_on_object_created(id);
            Ok(Some(id))
        })
    }

    /// RailroadBehavior creates each authored carriage on the locomotive's exact Team.
    pub(in crate::game_logic) fn create_railroad_carriage(
        &mut self,
        template: &str,
        locomotive: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        let locomotive = self.objects.lookup(&locomotive)?;
        let faction = locomotive.team;
        let controller = locomotive.owner_player_id;
        let team_name = locomotive.identity.team_instance_name.clone();
        let initial_team = locomotive
            .identity
            .team_instance_id
            .map(|id| SpawnTeam::active(&team_name, id));
        self.spawn_factory_object(
            FactorySpawn {
                initial_team,
                ..FactorySpawn::new(
                    template,
                    faction,
                    controller,
                    Vec3::ZERO,
                    FactoryCreationPurpose::AtCreation,
                )
            },
            None,
            effects,
        )
        .unwrap_or_else(|error| {
            log::error!("{error}");
            None
        })
    }

    /// TerrainLogic.cpp creates the neutral GenericBridge through ThingFactory,
    /// then the bridge constructor applies the marker, orientation and layer.
    pub(in crate::game_logic) fn create_terrain_bridge_actor(
        &mut self,
        position: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        const TEMPLATE: &str = "GenericBridge";
        // Receiving content resolves its authored ThingFactory entry. In a
        // standalone host, require an already admitted template.
        if self.definitions.object_content.receiving_module_content.is_none()
            && !self
                .definitions.templates
                .keys()
                .any(|name| name.eq_ignore_ascii_case(TEMPLATE))
        {
            return Ok(None);
        }
        self.spawn_factory_object(
            FactorySpawn::new(
                TEMPLATE,
                Team::Neutral,
                None,
                position,
                FactoryCreationPurpose::TerrainBridge,
            ),
            None,
            effects,
        )
    }

    /// Create an object for a specific controlling player while retaining the
    /// player's faction in `team` for INI/template and visual selection.
    pub fn create_object_for_player(
        &mut self,
        template_name: &str,
        owner_player_id: u32,
        position: Vec3,
    ) -> Option<ObjectId> {
        self.with_own_services_mut(|this| {
            this.create_object_for_player_with_effects(
                template_name,
                owner_player_id,
                position,
                None,
                &mut Default::default(),
            )
        })
    }

    pub(crate) fn create_object_for_player_with_effects(
        &mut self,
        template_name: &str,
        owner_player_id: u32,
        position: Vec3,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        // Independent callers retain the existing nonfallible surface until their
        // operation boundary is migrated; the selected factory never uses this adapter.
        self.create_object_for_player_with_effects_checked(
            template_name,
            owner_player_id,
            position,
            interpreter,
            ui,
        )
        .unwrap_or_else(|error| {
            log::error!("{error}");
            None
        })
    }

    pub(crate) fn create_object_for_player_with_effects_checked(
        &mut self,
        template_name: &str,
        owner_player_id: u32,
        position: Vec3,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        self.create_object_for_player_with_purpose(
            template_name,
            owner_player_id,
            position,
            FactoryCreationPurpose::AtCreation,
            interpreter,
            ui,
        )
    }

    pub(in crate::game_logic) fn create_skirmish_starter(
        &mut self,
        template_name: &str,
        owner_player_id: u32,
        position: Vec3,
        built_structure: bool,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        self.create_object_for_player_with_purpose(
            template_name,
            owner_player_id,
            position,
            FactoryCreationPurpose::SkirmishStarter { built_structure },
            None,
            ui,
        )
    }

    /// GameLogic.cpp placeNetworkBuildingsForPlayer invokes the Player
    /// notification even at frame zero. A starting yard records construction
    /// spending without charging the player's starting cash.
    fn score_skirmish_starter(&mut self, owner: u32, id: ObjectId, built_structure: bool) {
        let Some(object) = self.host_object(id) else {
            return;
        };
        let name = object.identity.template_name.clone();
        let kind = super::super::score_kind_of(object.get_template());
        let cost = built_structure.then(|| {
            self.modified_build_cost_supplies(
                owner,
                &name,
                object.thing().template.construction.build_cost.supplies,
            )
        });
        let scoring_enabled = self.is_scoring_enabled();
        let Some(player) = self.roster.players.get_mut(&owner) else {
            return;
        };
        if scoring_enabled {
            player.statistics.record_built(&name, &kind);
        }
        if let Some(cost) = cost {
            player.record_resources_spent(cost);
        }
    }

    fn create_object_for_player_with_purpose(
        &mut self,
        template_name: &str,
        owner_player_id: u32,
        position: Vec3,
        purpose: FactoryCreationPurpose,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        self.with_own_services_mut(|this| {
            let Some(player) = this.roster.players.get(&owner_player_id) else {
                return Ok(None);
            };
            let team = player.team;
            if team == Team::Neutral {
                return Ok(None);
            }
            let Some(id) = this.spawn_factory_object(
                FactorySpawn::new(
                    template_name,
                    team,
                    Some(owner_player_id),
                    position,
                    purpose,
                ),
                interpreter,
                ui,
            )?
            else {
                return Ok(None);
            };
            this.apply_cash_bounty_on_object_created(id);
            if let FactoryCreationPurpose::SkirmishStarter { built_structure } = purpose {
                this.score_skirmish_starter(owner_player_id, id, built_structure);
            }
            Ok(Some(id))
        })
    }

    pub(crate) fn create_object_for_owner_or_team_with_effects(
        &mut self,
        template_name: &str,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        // Independent callers retain the existing nonfallible surface until their
        // operation boundary is migrated; the selected factory never uses this adapter.
        self.create_object_for_owner_or_team_with_effects_checked(
            template_name,
            team,
            owner_player_id,
            position,
            interpreter,
            ui,
        )
        .unwrap_or_else(|error| {
            log::error!("{error}");
            None
        })
    }

    pub(crate) fn create_object_for_owner_or_team_with_effects_checked(
        &mut self,
        template_name: &str,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        match owner_player_id {
            Some(owner) => self.create_object_for_player_with_effects_checked(
                template_name,
                owner,
                position,
                interpreter,
                ui,
            ),
            None => self.create_object_with_script_effects_checked(
                template_name,
                team,
                position,
                interpreter,
                ui,
            ),
        }
    }

    /// The OCL spawn path needs the exact admitted object's identity because
    /// its factory callbacks can reenter and replace an object at the same ID.
    pub(crate) fn create_object_for_owner_or_team_with_birth_checked(
        &mut self,
        template_name: &str,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> FactoryResult {
        let spawn = FactorySpawn::new(
            template_name,
            team,
            owner_player_id,
            position,
            FactoryCreationPurpose::AtCreation,
        );
        self.spawn_for_owner_or_faction(spawn, interpreter, ui)
    }

    fn spawn_for_owner_or_faction(
        &mut self,
        mut spawn: FactorySpawn<'_>,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> FactoryResult {
        if let Some(owner) = spawn.owner_player_id {
            let Some(player) = self.roster.players.get(&owner) else {
                return Ok(None);
            };
            if player.team == Team::Neutral {
                return Ok(None);
            }
            spawn.team = player.team;
        } else {
            spawn.owner_player_id = self.unique_player_id_for_team(spawn.team);
        }
        self.spawn_with_bounty_checked(spawn, interpreter, ui)
    }

    /// Factory callbacks may have registered a live actor before failing.
    /// Keep its exact identity available to the caller for rollback.
    pub(in crate::game_logic) fn spawn_with_bounty_checked(
        &mut self,
        spawn: FactorySpawn<'_>,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> FactoryResult {
        let Some((id, birth)) = self.spawn_with_birth(spawn, interpreter, ui)? else {
            return Ok(None);
        };
        self.apply_cash_bounty_on_object_created(id);
        self.verify_factory_birth(id, birth)
            .map_err(|error| CheckedFactoryError {
                error,
                committed: Some((id, birth)),
            })?;
        Ok(Some((id, birth)))
    }

    #[cfg(test)]
    /// ProductionUpdate calls onCreate at allocation, but onBuildComplete
    /// only after exit and Player::onUnitCreated (CPP:798-825). Map/script
    /// creation retains its immediate completion behavior.
    pub(crate) fn create_production_object_for_owner_or_team(
        &mut self,
        template_name: &str,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
    ) -> Option<ObjectId> {
        self.create_production_object_for_owner_or_team_with_effects(
            template_name,
            team,
            owner_player_id,
            position,
            &mut Default::default(),
        )
    }

    pub(crate) fn create_production_object_for_owner_or_team_with_effects(
        &mut self,
        template_name: &str,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        let owner = owner_player_id.or_else(|| self.unique_player_id_for_team(team));
        let id = self
            .spawn_factory_object(
                FactorySpawn::new(
                    template_name,
                    team,
                    owner,
                    position,
                    FactoryCreationPurpose::ProductionExit,
                ),
                None,
                ui,
            )
            .unwrap_or_else(|error| {
                log::error!("{error}");
                None
            })?;
        self.apply_cash_bounty_on_object_created(id);
        Some(id)
    }

    #[cfg(test)]
    pub(crate) fn create_map_object_with_effects_checked(
        &mut self,
        template: &str,
        team: Team,
        owner: Option<u32>,
        position: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        match owner {
            Some(owner) => self.create_object_for_player_with_effects_checked(
                template, owner, position, None, effects,
            ),
            None => self
                .create_object_with_script_effects_checked(template, team, position, None, effects),
        }
    }
}
