//! Upgrade definitions selected by the driving match.
//!
//! C++ UpgradeCenter::findUpgrade supplies one immutable template to production.
//! Keep that identity while avoiding active-world discovery in host operations.
use super::{GameLogic, ObjectId, Team};
use game_engine::common::system::upgrade::{UpgradeTemplate, UpgradeType};
use std::sync::Arc;

/// The receiving player, producer and definition for one upgrade notification.
/// Keep the same template through presentation, module callbacks and accounting.
pub(super) struct UpgradeGrant<'a> {
    pub team: Team,
    pub player_id: u32,
    pub upgrade_name: &'a str,
    pub source: Option<ObjectId>,
    pub definition: Option<Arc<UpgradeTemplate>>,
}

impl UpgradeGrant<'_> {
    pub fn scope(&self) -> UpgradeType {
        upgrade_scope(self.upgrade_name, self.definition.as_deref())
    }
}

fn upgrade_scope(name: &str, definition: Option<&UpgradeTemplate>) -> UpgradeType {
    match definition {
        Some(template) => template.get_upgrade_type(),
        None if super::host_upgrades::is_object_scoped_upgrade_residual(name) => {
            UpgradeType::Object
        }
        None => UpgradeType::Player,
    }
}

impl GameLogic {
    pub(super) fn upgrade_grant<'a>(
        &self,
        team: Team,
        player_id: u32,
        upgrade_name: &'a str,
        source: Option<ObjectId>,
    ) -> UpgradeGrant<'a> {
        UpgradeGrant {
            team,
            player_id,
            upgrade_name,
            source,
            definition: self.upgrade_template(upgrade_name),
        }
    }

    /// Object.cpp:2410-2436 evaluates the combined mask in module order.
    /// The ordered pass already handles those modules. The remaining legacy
    /// effects need one name per grant, independent of HashSet iteration.
    fn player_research_names(&self, player: &super::Player) -> Vec<String> {
        // Both ledgers contain paid research. Older saves can also contain
        // grants only in unlocked_sciences. Prefer the exact catalog spelling
        // over a case alias, including when the template is object-scoped.
        #[derive(Eq, Ord, PartialEq, PartialOrd)]
        struct Grant<'a> {
            folded: String,
            bit: u32,
            name: &'a str,
            object_only: bool,
        }

        let mut grants = Vec::with_capacity(player.completed_upgrades.len());
        for name in player.completed_upgrades.union(&player.unlocked_sciences) {
            let rule = self.upgrade_template(name);
            // Upgrade.cpp:345-353 assigns bits in template allocation order.
            // Names without a bit follow the known templates.
            let bit = rule.as_ref().map_or(u128::BITS, |rule| {
                rule.get_mask().bits().trailing_zeros()
            });
            let object_only = upgrade_scope(name, rule.as_deref()) == UpgradeType::Object;
            grants.push(Grant { folded: name.to_ascii_lowercase(), bit, name, object_only });
        }
        grants.sort_unstable();
        grants.dedup_by(|a, b| a.folded == b.folded);
        grants.retain(|grant| !grant.object_only);
        grants.sort_by_key(|grant| grant.bit);
        grants.into_iter().map(|grant| grant.name.to_owned()).collect()
    }

    pub(crate) fn apply_player_research_residuals(
        &mut self,
        object_id: ObjectId,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(obj) = self.objects.get(&object_id) else {
            return Ok(());
        };
        let birth = std::sync::Arc::downgrade(&obj.display.visual_draw_identity_token);
        // Object::updateUpgradeModules never runs for construction or an
        // object already marked destroyed, even if it is still in a Team.
        if obj.under_construction_status() || obj.status.destroyed {
            return Ok(());
        }
        let Some(player) = obj.owner_player_id.and_then(|id| self.get_player(id)) else {
            return Ok(());
        };
        for name in self.player_research_names(player) {
            if !self.object_birth_matches(object_id, &birth) {
                return Ok(());
            }
            self.apply_player_research_with_interpreter_checked(
                object_id,
                &name,
                interpreter,
                effects,
            )?;
        }
        Ok(())
    }

    /// Freeze only presentation facts at this input operation's original phase.
    /// The lookup retains the same receiving catalog handle, never a selector.
    pub(crate) fn receiving_upgrade_tooltip_observer(
        &self,
    ) -> impl Fn(
        &str,
        &str,
    )
        -> game_engine::common::thing::receiving_module_content::UpgradeTooltipObservation
    + 'static {
        let player = self.local_player_id().and_then(|id| self.get_player(id));
        let completed = player
            .map(|player| player.completed_upgrades.clone())
            .unwrap_or_default();
        let selected_upgrades = player
            .and_then(|player| player.selected_objects.first())
            .and_then(|id| self.objects.get(id))
            .map(|object| object.armament.upgrades.applied_upgrades.clone());
        let definitions = self.definitions.map_definitions.upgrade_definitions.clone();
        let commands = self
            .definitions.object_content.receiving_module_content
            .as_ref()
            .map(|content| content.action_definitions_shared());
        let sciences = self.definitions.object_content.receiving_module_content.as_ref().map(|content| content.science_facts());
        let owned = player.zip(sciences.as_deref()).map(|(player, facts)| {
            player.unlocked_sciences.iter().chain(&completed)
                .filter_map(|name| facts.science(name))
                .collect::<Vec<_>>()
        }).unwrap_or_default();
        move |command, name| {
            let template = definitions.find_upgrade(name);
            let completed = completed
                .iter()
                .any(|owned| owned.eq_ignore_ascii_case(name));
            game_engine::common::thing::receiving_module_content::UpgradeTooltipObservation {
                command: commands.as_ref().and_then(|catalog| {
                    let mut button = catalog.buttons.find_command_button_resolved(command)?.clone();
                    // ControlBarPopupDescription.cpp:247-280,498-505. Only the
                    // hover copy gets the next unowned rank's text and price.
                    // A fully purchased command still describes its last rank.
                    if button.command.eq_ignore_ascii_case("PURCHASE_SCIENCE")
                        && let Some(id) = button.parsed_science_required.iter()
                            .find(|id| !owned.contains(id))
                            .or_else(|| button.parsed_science_required.last())
                        && let Some(info) = sciences.as_ref()?.definitions().find_science_info(*id)
                    {
                        button.text_label.clone_from(&info.display_name);
                        button.descriptive_text.clone_from(&info.description);
                        button.purchase_cost = info.science_purchase_point_cost;
                    }
                    Some(button)
                }),
                object_completed: selected_upgrades
                    .as_ref()
                    .is_some_and(|tags| tags.iter().any(|owned| owned.eq_ignore_ascii_case(name))),
                object_affected: selected_upgrades.as_ref().map(|tags| {
                    crate::game_logic::host_slave_drones::slave_drone_affected_by_upgrade(
                        name,
                        tags.iter().map(String::as_str),
                    )
                }),
                template,
                completed,
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn add_completed_player_upgrade(&mut self, player_id: u32, name: &str) {
        self.add_completed_player_upgrade_with_effects(player_id, name, &mut Default::default())
    }

    #[cfg(test)]
    pub(crate) fn add_completed_player_upgrade_with_effects(
        &mut self,
        player_id: u32,
        name: &str,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        self.add_completed_player_upgrade_with_interpreter_and_effects(
            player_id, name, None, effects,
        )
        .unwrap()
    }
    pub(crate) fn add_completed_player_upgrade_with_interpreter_and_effects(
        &mut self,
        player_id: u32,
        name: &str,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(player) = self.get_player_mut(player_id) else {
            return Ok(());
        };
        player.add_completed_upgrade(name);
        let team = player.team;
        let grant = self.upgrade_grant(team, player_id, name, None);
        self.apply_upgrade_modules(&grant, interpreter, effects)?;
        // Same Player::addUpgrade completion edge for free/script grants.
        if self.is_local_player(player_id)
            && let Some(ui) = effects.ui.as_deref_mut()
        {
            ui.mark_control_bar_dirty();
        }
        Ok(())
    }

    /// Snapshot masks are restored before resumed gameplay; do not replay modules/accounting.
    pub(crate) fn restore_completed_player_upgrade(&mut self, player_id: u32, name: &str) {
        if let Some(player) = self.get_player_mut(player_id) {
            player.add_completed_upgrade(name);
        }
    }

    pub(crate) fn upgrade_template(&self, name: &str) -> Option<Arc<UpgradeTemplate>> {
        self.definitions.map_definitions.upgrade_definitions.find_upgrade(name)
    }

    pub(crate) fn is_object_scoped_upgrade(&self, name: &str) -> bool {
        self.upgrade_type(name) == UpgradeType::Object
    }

    pub(crate) fn upgrade_type(&self, name: &str) -> UpgradeType {
        upgrade_scope(name, self.upgrade_template(name).as_deref())
    }

    /// Authored seconds; conversion to logic frames stays with production.
    pub(crate) fn upgrade_research_time_secs(&self, name: &str) -> f32 {
        self.upgrade_template(name)
            .map(|template| template.get_build_time())
            .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
            .unwrap_or_else(|| {
                super::host_upgrades::HostUpgradeKind::from_name(name).retail_build_time_secs()
            })
            .max(1.0 / 30.0)
    }
}

#[cfg(test)]
pub(crate) fn register_test_upgrade(
    logic: &mut GameLogic,
    name: &str,
    kind: &str,
    cost: u32,
    seconds: u32,
) {
    let mut source =
        format!("Upgrade {name}\nType = {kind}\nBuildCost = {cost}\nBuildTime = {seconds}\nEnd\n");
    let center = &mut logic.definitions.map_definitions.upgrade_definitions;
    let mut ini = game_engine::common::ini::INI::new();
    ini.with_inline_source(&source, |ini| {
        ini.read_line()?;
        center
            .parse_upgrade_definition(ini)
            .map_err(|_| game_engine::common::ini::INIError::InvalidData)
    })
    .expect("register world upgrade");
    // Fixture authoring supplies baseline content, not a map override.
    logic.definitions.map_definitions.upgrade_definition_base = logic.definitions.map_definitions.upgrade_definitions.clone();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Player, Team};
    use crate::save_load::snapshot::SnapshotBuilder;

    const NAME: &str = "Upgrade_ExplicitWorldRules";

    #[test]
    fn research_replay_uses_the_receiving_mask_order_and_filters_object_aliases() {
        let mut world = GameLogic::new();
        register_test_upgrade(&mut world, "Upgrade_Z", "PLAYER", 0, 1);
        register_test_upgrade(&mut world, "Upgrade_A", "PLAYER", 0, 1);
        register_test_upgrade(&mut world, "Upgrade_Local", "OBJECT", 0, 1);
        let mut owner = Player::new(0, Team::USA, "Owner", true);
        for name in ["Upgrade_A", "Upgrade_Local", "Upgrade_Z", "upgrade_local", "upgrade_z"] {
            owner.add_completed_upgrade(name);
        }
        owner.unlocked_sciences.insert("Legacy".into());
        assert_eq!(world.player_research_names(&owner), ["Upgrade_Z", "Upgrade_A", "Legacy"]);
    }

    #[test]
    fn upgrade_definitions_follow_driving_world_with_equal_names() {
        let mut a = GameLogic::new();
        register_test_upgrade(&mut a, NAME, "PLAYER", 321, 7);
        let mut b = GameLogic::new();
        register_test_upgrade(&mut b, NAME, "OBJECT", 654, 19);
        let a_template = a.upgrade_template(NAME).unwrap();
        let b_template = b.upgrade_template(NAME).unwrap();
        assert!(!Arc::ptr_eq(&a_template, &b_template));
        for _ in 0..3 {
            assert!(!a.is_object_scoped_upgrade(NAME));
            assert!(b.is_object_scoped_upgrade(NAME));
            assert_eq!(a.upgrade_research_time_secs(NAME), 7.0);
            assert_eq!(b.upgrade_research_time_secs(NAME), 19.0);
            assert_eq!(a.upgrade_template(NAME).unwrap().get_cost(), 321);
        }
        register_test_upgrade(&mut b, NAME, "PLAYER", 900, 11);
        assert_eq!(a.upgrade_research_time_secs(NAME), 7.0);
        assert_eq!(b.upgrade_research_time_secs(NAME), 11.0);
        drop(b);
        assert!(Arc::ptr_eq(&a_template, &a.upgrade_template(NAME).unwrap()));
        assert_eq!(a.upgrade_research_time_secs(NAME), 7.0);
    }

    #[test]
    fn completed_upgrade_snapshot_uses_source_world_type() {
        let mut source = GameLogic::new();
        register_test_upgrade(&mut source, NAME, "PLAYER", 321, 7);
        source.add_player(Player::new(1, Team::USA, "RulesSource", true));
        source
            .host_upgrades_mut()
            .record_queue(NAME, Team::USA, 1, 0, None);
        source.host_upgrades_mut().record_complete(NAME, 1, 10, 0);
        let mut other = GameLogic::new();
        register_test_upgrade(&mut other, NAME, "OBJECT", 654, 19);
        let snapshot = SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap();
        assert!(
            snapshot
                .players
                .iter()
                .find(|p| p.id == 1)
                .unwrap()
                .upgrades
                .iter()
                .any(|s| s == NAME)
        );
        assert!(other.is_object_scoped_upgrade(NAME));
    }
}

#[cfg(all(test, feature = "game_client"))]
#[path = "upgrade_tooltip_owner_tests.rs"]
mod upgrade_tooltip_owner_tests;
