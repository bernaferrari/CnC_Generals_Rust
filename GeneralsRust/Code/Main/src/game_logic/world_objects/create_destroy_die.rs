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

pub(crate) struct CheckedFactoryError {
    pub(crate) error: generals_sim::GameLogicError,
    pub(crate) committed: Option<(ObjectId, (u64, u64))>,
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
mod create_modules;
mod death;
mod factory_constructor;
mod factory_entries;
mod factory_init;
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
    object.continuous_fire_level = 0;
    object.continuous_fire_coast_until_frame = 0;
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
        self.with_own_services_mut(|this| {
            let owner_player_id = this.unique_player_id_for_team(team);
            let id = this.create_object_with_owner(
                template_name,
                team,
                owner_player_id,
                position,
                FactoryCreationPurpose::AtCreation,
            )?;
            this.apply_cash_bounty_on_object_created(id);
            Some(id)
        })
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
            let Some(id) = this.create_object_with_initial_team_and_ui_checked(
                template_name,
                team,
                owner_player_id,
                position,
                FactoryCreationPurpose::AtCreation,
                None,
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
        let team_name = locomotive.team_instance_name.clone();
        let initial_team = locomotive
            .team_instance_id
            .map(|id| (team_name.as_str(), id, true));
        self.create_object_with_initial_team_and_ui_checked(
            template,
            faction,
            controller,
            Vec3::ZERO,
            FactoryCreationPurpose::AtCreation,
            initial_team,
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
        if self.receiving_module_content.is_none()
            && !self
                .templates
                .keys()
                .any(|name| name.eq_ignore_ascii_case(TEMPLATE))
        {
            return Ok(None);
        }
        self.create_object_with_initial_team_and_ui_checked(
            TEMPLATE,
            Team::Neutral,
            None,
            position,
            FactoryCreationPurpose::TerrainBridge,
            None,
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
        let name = object.template_name.clone();
        let kind = super::super::score_kind_of(object.get_template());
        let cost = built_structure.then(|| {
            self.modified_build_cost_supplies(
                owner,
                &name,
                object.thing().template.build_cost.supplies,
            )
        });
        let scoring_enabled = self.is_scoring_enabled();
        let Some(player) = self.players.get_mut(&owner) else {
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
            let Some(player) = this.players.get(&owner_player_id) else {
                return Ok(None);
            };
            let team = player.team;
            if team == Team::Neutral {
                return Ok(None);
            }
            let Some(id) = this.create_object_with_initial_team_and_ui_checked(
                template_name,
                team,
                Some(owner_player_id),
                position,
                purpose,
                None,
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

    /// Create through a player-aware path when a caller has exact provenance,
    /// otherwise retain the legacy faction-only creation behavior.  This is a
    /// small boundary helper for systems whose old payloads carried `Team`
    /// while newer producer/map paths also carry the controlling player.
    pub(crate) fn create_object_for_owner_or_team(
        &mut self,
        template_name: &str,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
    ) -> Option<ObjectId> {
        self.create_object_for_owner_or_team_with_effects(
            template_name,
            team,
            owner_player_id,
            position,
            None,
            &mut Default::default(),
        )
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
    ) -> Result<Option<(ObjectId, (u64, u64))>, CheckedFactoryError> {
        self.create_object_for_owner_or_team_with_birth_and_purpose_checked(
            template_name,
            team,
            owner_player_id,
            position,
            FactoryCreationPurpose::AtCreation,
            interpreter,
            ui,
        )
    }

    fn create_object_for_owner_or_team_with_birth_and_purpose_checked(
        &mut self,
        template_name: &str,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        creation_purpose: FactoryCreationPurpose,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Result<Option<(ObjectId, (u64, u64))>, CheckedFactoryError> {
        let (team, owner_player_id) = match owner_player_id {
            Some(owner) => {
                let Some(player) = self.players.get(&owner) else {
                    return Ok(None);
                };
                if player.team == Team::Neutral {
                    return Ok(None);
                }
                (player.team, Some(owner))
            }
            None => (team, self.unique_player_id_for_team(team)),
        };
        let mut birth = None;
        let creation = self.create_object_with_initial_team_and_ui_birth_checked(
            template_name,
            team,
            owner_player_id,
            position,
            creation_purpose,
            None,
            interpreter,
            ui,
            Some(&mut birth),
        );
        self.complete_birth_checked_creation(creation, birth)
    }

    fn complete_birth_checked_creation(
        &mut self,
        creation: generals_sim::GameLogicResult<Option<ObjectId>>,
        birth: Option<(ObjectId, (u64, u64))>,
    ) -> Result<Option<(ObjectId, (u64, u64))>, CheckedFactoryError> {
        let id = match creation {
            Ok(Some(id)) => id,
            Ok(None) => return Ok(None),
            Err(error) => {
                return Err(CheckedFactoryError {
                    error,
                    committed: birth,
                });
            }
        };
        let Some((birth_id, birth)) = birth else {
            return Err(CheckedFactoryError {
                error: generals_sim::GameLogicError::InvalidObject(id.0),
                committed: None,
            });
        };
        if birth_id != id || !self.spawn_identity_matches(id, birth.0, birth.1) {
            return Err(CheckedFactoryError {
                error: generals_sim::GameLogicError::InvalidObject(id.0),
                committed: Some((birth_id, birth)),
            });
        }
        self.apply_cash_bounty_on_object_created(id);
        if !self.spawn_identity_matches(id, birth.0, birth.1) {
            return Err(CheckedFactoryError {
                error: generals_sim::GameLogicError::InvalidObject(id.0),
                committed: Some((id, birth)),
            });
        }
        Ok(Some((id, birth)))
    }

    /// Create through the receiving world's factory while retaining the
    /// caller's exact Team instance. C++ ThingFactory::newObject(thing, Team*)
    /// carries more identity than a faction plus controlling player.
    pub(crate) fn create_object_for_exact_team_with_birth_checked(
        &mut self,
        template_name: &str,
        team: Team,
        owner_player_id: Option<u32>,
        team_name: &str,
        team_identity: u32,
        position: Vec3,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Result<Option<(ObjectId, (u64, u64))>, CheckedFactoryError> {
        let mut birth = None;
        let creation = self.create_object_with_initial_team_and_ui_birth_checked(
            template_name,
            team,
            owner_player_id,
            position,
            FactoryCreationPurpose::AtCreation,
            Some((team_name, team_identity, true)),
            interpreter,
            ui,
            Some(&mut birth),
        );
        self.complete_birth_checked_creation(creation, birth)
    }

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
        let id = self.create_object_with_initial_team_and_ui(
            template_name,
            team,
            owner,
            position,
            FactoryCreationPurpose::ProductionExit,
            None,
            None,
            ui,
        )?;
        self.apply_cash_bounty_on_object_created(id);
        Some(id)
    }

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
