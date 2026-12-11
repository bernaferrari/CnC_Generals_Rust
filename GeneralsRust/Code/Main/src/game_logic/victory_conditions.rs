/*
** Command & Conquer Generals Zero Hour(tm) - Victory Conditions
** Mirrors GeneralsMD/Code/GameEngine/Source/GameLogic/ScriptEngine/VictoryConditions.cpp
**
** The judgment/state machine lives in `generals_sim::victory_conditions`.
** This Main module is the host projection boundary: it freezes Player,
** Object, PlayerTemplate, and Team relationship facts into plain sim inputs,
** and retains the Main-owned map/campaign victory-rule parsing.
*/

use game_engine::common::rts::player_template::PlayerTemplateStore;
use generals_sim::kind_of::KindOfSet;
use log::{debug, warn};
use std::collections::HashMap;

use crate::config::{ConfigValue, IniParser, LoadMode};

use super::{
    GameLogic, KindOf, Team,
    game_logic::{GameMode, Player, PlayerTemplateIdentity},
    object::Object,
    victory::VictoryCondition,
};

pub use generals_sim::victory_conditions::{
    AllianceNotification, AllianceState, VictoryAllianceInput, VictoryArmyCensus,
    VictoryConditions, VictoryGameMode, VictoryObjectView, VictoryPlayerTemplateIdentity,
    VictoryPlayerView, VictoryProjection, VictoryType,
};

pub(crate) fn victory_game_mode(mode: GameMode) -> VictoryGameMode {
    match mode {
        GameMode::SinglePlayer => VictoryGameMode::SinglePlayer,
        GameMode::Skirmish => VictoryGameMode::Skirmish,
        GameMode::Multiplayer => VictoryGameMode::Multiplayer,
        GameMode::Replay => VictoryGameMode::Replay,
        GameMode::Internet => VictoryGameMode::Internet,
        GameMode::Lan => VictoryGameMode::Lan,
        GameMode::Shell => VictoryGameMode::Shell,
        GameMode::None => VictoryGameMode::None,
    }
}

/// C++ `TheRecorder->isMultiplayer()`: skirmish / network / replay of those.
/// Campaign (`GAME_SINGLE_PLAYER`) and shell never run this evaluator.
pub fn is_multiplayer_or_skirmish_victory(mode: GameMode) -> bool {
    generals_sim::victory_conditions::is_multiplayer_or_skirmish_victory(victory_game_mode(mode))
}

/// C++ `Player::getRelationship(const Team*)` (`Player.cpp:542-572`).
/// Team-id override (`PLAYER_SET_OVERRIDE_RELATION_TO_TEAM`) wins first,
/// then the receiving player->player map, then lobby
/// `alliance_team` as the initial slot-team default.
fn live_player_relationship(
    source: &Player,
    target: &Player,
    team_factory: Option<&gamelogic::team::TeamFactoryHandle>,
) -> game_engine::common::game_common::Relationship {
    use game_engine::common::game_common::Relationship;
    let target_team = target.default_team_id.or_else(|| {
        let factory = team_factory?;
        default_team_instance_names(target)
            .into_iter()
            .find_map(|name| GameLogic::team_id_for_relationship(factory, None, &name))
    });
    if let Some(rel) = target_team.and_then(|id| source.team_relationship_override(id)) {
        return rel;
    }
    if source.id == target.id {
        return Relationship::Allies;
    }
    if let Some(rel) = source.map_relationship(target.id) {
        return rel;
    }
    if source.alliance_team >= 0 && source.alliance_team == target.alliance_team {
        Relationship::Allies
    } else if source.alliance_team >= 0 && target.alliance_team >= 0 {
        Relationship::Enemies
    } else {
        Relationship::Neutral
    }
}

/// C++ `"team" + playerName` default team plus leftover / `teamplayerN` aliases.
fn default_team_instance_names(player: &Player) -> Vec<String> {
    let mut names = Vec::new();
    let push = |names: &mut Vec<String>, raw: String| {
        let name = raw.trim();
        if name.is_empty() {
            return;
        }
        if !names
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(name))
        {
            names.push(name.to_string());
        }
    };
    // Authored receiving identity determines the real default singleton Team.
    // Editable display labels and foreign Core slots cannot replace it.
    if let Some(identity) = player.script_identity().filter(|name| !name.is_empty()) {
        return vec![format!("team{identity}")];
    }
    let host_name = player.name.trim();
    if !host_name.is_empty() {
        push(&mut names, format!("team{host_name}"));
    }
    let map_name = player.map_side.map_player_name.trim();
    if !map_name.is_empty() {
        push(&mut names, format!("team{map_name}"));
    }
    push(&mut names, format!("teamplayer{}", player.id));
    names
}

/// C++ `VictoryConditions::areAllies`.
/// Mutual `Player::getRelationship(getDefaultTeam())` ALLIES and not the same player.
/// Team-id overrides (`PLAYER_SET_OVERRIDE_RELATION_TO_TEAM`) win first;
/// live host `map_relationship` (PLAYER_RELATES / map playerAllies) next;
/// lobby `alliance_team` is the initial slot-team default when neither map is set.
fn live_players_are_allies(
    a: &Player,
    b: &Player,
    team_factory: Option<&gamelogic::team::TeamFactoryHandle>,
) -> bool {
    use game_engine::common::game_common::Relationship;
    if a.id == b.id {
        return false;
    }
    live_player_relationship(a, b, team_factory) == Relationship::Allies
        && live_player_relationship(b, a, team_factory) == Relationship::Allies
}

fn sorted_players(players: &game_engine::common::fast_hash::FxHashMap<u32, Player>) -> Vec<&Player> {
    let mut roster: Vec<&Player> = players.values().collect();
    // C++ iterates the player list in slot order. Sorting also removes the old
    // HashMap-order nondeterminism from same-frame defeat event ordering.
    roster.sort_by_key(|player| player.id);
    roster
}

/// Project the PlayerTemplate part of `cachePlayerPtrs`. Missing host bindings
/// retain the original permissive fallback; a bound identity must resolve to a
/// non-observer, non-FactionCivilian template. Team/observer exclusion itself
/// remains in the sim evaluator.
fn projected_template_playable(
    player: &Player,
    identities: &HashMap<u32, PlayerTemplateIdentity>,
    definitions: Option<&PlayerTemplateStore>,
) -> bool {
    let Some(ident) = identities.get(&player.id) else {
        return true;
    };
    let playable = |template: &game_engine::common::rts::player_template::PlayerTemplate| {
        !template.is_observer() && !template.get_name().eq_ignore_ascii_case("FactionCivilian")
    };
    match definitions {
        Some(store) => ident.resolve_in(store).is_some_and(playable),
        None => ident.resolve().as_ref().is_some_and(playable),
    }
}

fn victory_player_views(
    players: &game_engine::common::fast_hash::FxHashMap<u32, Player>,
    identities: &HashMap<u32, PlayerTemplateIdentity>,
    definitions: Option<&PlayerTemplateStore>,
) -> Vec<VictoryPlayerView> {
    sorted_players(players)
        .into_iter()
        .map(|player| {
            VictoryPlayerView::new(
                player.id,
                player.team,
                player.is_observer,
                projected_template_playable(player, identities, definitions),
            )
        })
        .collect()
}

fn victory_alliance_input(
    players: &game_engine::common::fast_hash::FxHashMap<u32, Player>,
    team_factory: Option<&gamelogic::team::TeamFactoryHandle>,
) -> VictoryAllianceInput {
    let roster = sorted_players(players);
    let mut allies = VictoryAllianceInput::new();
    for (index, a) in roster.iter().copied().enumerate() {
        for b in roster[index + 1..].iter().copied() {
            if live_players_are_allies(a, b, team_factory) {
                allies.insert_mutual(a.id, b.id);
            }
        }
    }
    allies
}

/// Victory classification only consumes these five KindOf facts. Projecting
/// the relevant bits keeps the per-frame census small while the sim still owns
/// the C++ Team-query judgment using those bits.
fn victory_kind_of_projection(obj: &Object) -> KindOfSet {
    let mut kinds = KindOfSet::new();
    for kind in [
        KindOf::Structure,
        KindOf::MpCountForVictory,
        KindOf::Projectile,
        KindOf::Mine,
        KindOf::Inert,
    ] {
        if obj.is_kind_of(kind) {
            kinds.insert(kind);
        }
    }
    kinds
}

fn victory_object_views(objects: crate::game_logic::HostObjectRead<'_>) -> Vec<VictoryObjectView> {
    objects
        .registered_values()
        .map(|obj| {
            VictoryObjectView::new(
                obj.owner_player_id,
                obj.team,
                victory_kind_of_projection(obj),
                obj.is_alive(),
            )
        })
        .collect()
}

fn project_template_identities(
    identities: &HashMap<u32, PlayerTemplateIdentity>,
) -> HashMap<u32, VictoryPlayerTemplateIdentity> {
    identities
        .iter()
        .map(|(&id, ident)| {
            (
                id,
                VictoryPlayerTemplateIdentity::new(
                    ident.template_name.clone(),
                    ident.template_index,
                ),
            )
        })
        .collect()
}

fn unproject_template_identities(
    identities: &HashMap<u32, VictoryPlayerTemplateIdentity>,
) -> HashMap<u32, PlayerTemplateIdentity> {
    identities
        .iter()
        .map(|(&id, ident)| {
            (
                id,
                PlayerTemplateIdentity {
                    template_name: ident.template_name.clone(),
                    template_index: ident.template_index,
                },
            )
        })
        .collect()
}

fn census_for_projected_player(
    player: &VictoryPlayerView,
    players: &[VictoryPlayerView],
    objects: &[VictoryObjectView],
) -> VictoryArmyCensus {
    let unique_owner =
        generals_sim::victory_conditions::unique_faction_owner(players, player.team);
    let mut census = VictoryArmyCensus::default();
    for obj in objects {
        if census.observe_object(obj, player, unique_owner) {
            break;
        }
    }
    census
}

fn host_victory_projection(
    players: &game_engine::common::fast_hash::FxHashMap<u32, Player>,
    objects: crate::game_logic::HostObjectRead<'_>,
    identities: &HashMap<u32, PlayerTemplateIdentity>,
    definitions: Option<&PlayerTemplateStore>,
    team_factory: Option<&gamelogic::team::TeamFactoryHandle>,
) -> VictoryProjection {
    let player_views = victory_player_views(players, identities, definitions);
    let mut armies: HashMap<u32, VictoryArmyCensus> = HashMap::with_capacity(player_views.len());
    let mut incomplete_count = 0usize;
    for player in &player_views {
        armies.insert(player.id, VictoryArmyCensus::default());
        if generals_sim::victory_conditions::is_playable_victory_player(player) {
            incomplete_count += 1;
        }
    }
    let unique_usa =
        generals_sim::victory_conditions::unique_faction_owner(&player_views, Team::USA);
    let unique_china =
        generals_sim::victory_conditions::unique_faction_owner(&player_views, Team::China);
    let unique_gla =
        generals_sim::victory_conditions::unique_faction_owner(&player_views, Team::GLA);
    // Single pass directly over live objects: avoids allocating a 189-element
    // `Vec<VictoryObjectView>`, avoids constructing 189 `KindOfSet`s, and
    // short-circuits once every playable player's census is complete.
    for obj in objects.registered_values() {
        if incomplete_count == 0 {
            break;
        }
        if !obj.is_alive() {
            continue;
        }
        let owner_id = match obj.owner_player_id {
            Some(owner) => owner,
            None => match obj.team {
                Team::USA => match unique_usa {
                    Some(id) => id,
                    None => continue,
                },
                Team::China => match unique_china {
                    Some(id) => id,
                    None => continue,
                },
                Team::GLA => match unique_gla {
                    Some(id) => id,
                    None => continue,
                },
                _ => continue,
            },
        };
        let Some(census) = armies.get_mut(&owner_id) else {
            continue;
        };
        if census.is_complete() {
            continue;
        }
        let is_structure = obj.is_kind_of(KindOf::Structure);
        let is_projectile = obj.is_kind_of(KindOf::Projectile);
        let is_mine = obj.is_kind_of(KindOf::Mine);
        if !is_projectile && !is_mine && !obj.is_kind_of(KindOf::Inert) {
            census.has_any_objects = true;
        }
        if is_structure && obj.is_kind_of(KindOf::MpCountForVictory) {
            census.has_structures = true;
        } else if !is_structure && !is_projectile && !is_mine {
            census.has_units = true;
        }
        if census.is_complete() {
            // Only playable players contribute to `incomplete_count`; check
            // whether this owner is playable before decrementing.
            if player_views
                .iter()
                .find(|p| p.id == owner_id)
                .is_some_and(generals_sim::victory_conditions::is_playable_victory_player)
            {
                incomplete_count = incomplete_count.saturating_sub(1);
            }
        }
    }

    VictoryProjection {
        players: player_views,
        armies,
        allies: victory_alliance_input(players, team_factory),
        player_templates: project_template_identities(identities),
    }
}

/// Freeze the receiving world at the C++ victory phase and evaluate the
/// sim-owned VictoryConditions state machine.
pub(crate) fn evaluate_host_victory_with_factory(
    conditions: &mut VictoryConditions,
    players: &game_engine::common::fast_hash::FxHashMap<u32, Player>,
    objects: crate::game_logic::HostObjectRead<'_>,
    frame: u32,
    game_mode: GameMode,
    identities: &HashMap<u32, PlayerTemplateIdentity>,
    definitions: Option<&PlayerTemplateStore>,
    team_factory: Option<&gamelogic::team::TeamFactoryHandle>,
) -> Option<VictoryCondition> {
    let projection = host_victory_projection(
        players,
        objects,
        identities,
        definitions,
        team_factory,
    );
    conditions.evaluate(&projection, frame, victory_game_mode(game_mode))
}

fn cached_query_projection(
    conditions: &VictoryConditions,
    players: &game_engine::common::fast_hash::FxHashMap<u32, Player>,
    definitions: Option<&PlayerTemplateStore>,
) -> (Vec<VictoryPlayerView>, VictoryAllianceInput) {
    let cached_identities = unproject_template_identities(conditions.player_templates());
    (
        victory_player_views(players, &cached_identities, definitions),
        // The original query methods did not borrow the live team factory.
        // Team-id overrides still apply through Player::default_team_id.
        victory_alliance_input(players, None),
    )
}

/// C++ `VictoryConditions::isLocalAlliedVictory`, using the receiving
/// session's selected local player and the evaluator's cached template census.
pub(crate) fn host_is_local_allied_victory(
    conditions: &VictoryConditions,
    players: &game_engine::common::fast_hash::FxHashMap<u32, Player>,
    definitions: Option<&PlayerTemplateStore>,
    local_player_id: Option<u32>,
) -> bool {
    if !conditions.is_single_alliance_remaining() {
        return false;
    }
    let (player_views, allies) = cached_query_projection(conditions, players, definitions);
    conditions.is_local_allied_victory(&player_views, &allies, local_player_id)
}

/// C++ `VictoryConditions::isLocalAlliedDefeat`.
pub(crate) fn host_is_local_allied_defeat(
    conditions: &VictoryConditions,
    players: &game_engine::common::fast_hash::FxHashMap<u32, Player>,
    definitions: Option<&PlayerTemplateStore>,
    local_player_id: Option<u32>,
) -> bool {
    if !conditions.is_single_alliance_remaining() {
        return false;
    }
    let (player_views, allies) = cached_query_projection(conditions, players, definitions);
    conditions.is_local_allied_defeat(&player_views, &allies, local_player_id)
}

/// Receiving VictoryConditions is the sole defeat-status owner.
pub(crate) fn host_local_player_defeated(
    conditions: &VictoryConditions,
    players: &game_engine::common::fast_hash::FxHashMap<u32, Player>,
    local_player_id: Option<u32>,
) -> bool {
    local_player_id.is_some_and(|id| {
        conditions.is_player_defeated(id)
            && players.get(&id).is_some_and(|player| !player.is_observer)
    })
}

/// C++ `VictoryConditions::hasSinglePlayerBeenDefeated` for one host player.
pub(crate) fn host_has_single_player_been_defeated(
    conditions: &VictoryConditions,
    player: &Player,
    players: &game_engine::common::fast_hash::FxHashMap<u32, Player>,
    objects: crate::game_logic::HostObjectRead<'_>,
    definitions: Option<&PlayerTemplateStore>,
) -> bool {
    let cached_identities = unproject_template_identities(conditions.player_templates());
    let player_views = victory_player_views(players, &cached_identities, definitions);
    let Some(player_view) = player_views.iter().find(|view| view.id == player.id).copied() else {
        return false;
    };
    let object_views = victory_object_views(objects);
    let census = census_for_projected_player(&player_view, &player_views, &object_views);
    conditions.has_single_player_been_defeated(census)
}

pub fn victory_rules_for_map(
    map_name: &str,
    campaign_context: Option<&crate::save_load::CampaignMapContext>,
) -> VictoryType {
    let rules = campaign_context
        .and_then(|context| context.base_victory_rules.as_deref())
        .map(|rules| rules.victory_for(map_name))
        .unwrap_or_default();

    if rules != VictoryType::default() {
        return rules;
    }

    campaign_victory_override(map_name, campaign_context).unwrap_or(rules)
}

#[derive(Debug, Clone, Default)]
pub struct MapVictoryRules {
    default: VictoryType,
    overrides: HashMap<String, VictoryType>,
}

impl MapVictoryRules {
    /// Parse source texts in the same order used by the application loader.
    /// The caller owns content resolution; this value is immutable after admission.
    pub fn from_ordered_sources(sources: &[(&str, String)]) -> Self {
        let mut parser = IniParser::new();
        let mut loaded = false;
        for (path, text) in sources {
            match parser.load_from_string(text, LoadMode::MultiFile) {
                Ok(_) => {
                    debug!("Loaded map victory rules from {path}");
                    loaded = true;
                }
                Err(err) => warn!("Failed to load map victory rules {path}: {err}"),
            }
        }

        if !loaded {
            return Self {
                default: VictoryType::default(),
                overrides: HashMap::new(),
            };
        }

        let mut default_rules = VictoryType::default();
        let mut overrides = HashMap::new();

        for (section, values) in parser.get_config() {
            if values.is_empty() {
                continue;
            }
            let require_units = read_bool(values.get("requireunits"), true);
            let require_buildings = read_bool(values.get("requirebuildings"), true);
            let mut rules = VictoryType::from_requirements(require_units, require_buildings);

            if let Some(configured) = values.get("victory").and_then(parse_victory_string) {
                rules = configured;
            }

            if section == "default" {
                default_rules = rules;
            } else {
                overrides.insert(section.to_lowercase(), rules);
            }
        }

        Self {
            default: default_rules,
            overrides,
        }
    }

    fn victory_for(&self, map_name: &str) -> VictoryType {
        if map_name.is_empty() {
            return self.default;
        }
        let normalized = map_name.to_lowercase();
        self.overrides
            .get(&normalized)
            .copied()
            .unwrap_or(self.default)
    }
}

fn read_bool(value: Option<&ConfigValue>, default: bool) -> bool {
    match value {
        Some(ConfigValue::Boolean(b)) => *b,
        Some(ConfigValue::Integer(i)) => *i != 0,
        Some(ConfigValue::Float(f)) => *f != 0.0,
        Some(ConfigValue::String(s)) => match s.trim().to_lowercase().as_str() {
            "true" | "yes" | "on" | "1" => true,
            "false" | "no" | "off" | "0" => false,
            _ => default,
        },
        _ => default,
    }
}

fn parse_victory_string(value: &ConfigValue) -> Option<VictoryType> {
    match value {
        ConfigValue::String(text) => {
            let tokens = text
                .split([',', '|', '+', ';'])
                .map(|token| token.trim().to_lowercase())
                .filter(|token| !token.is_empty());

            let mut rules = VictoryType::empty();
            let mut saw_token = false;
            for token in tokens {
                saw_token = true;
                match token.as_str() {
                    "annihilation" | "standard" | "default" => {
                        rules = VictoryType::NO_BUILDINGS | VictoryType::NO_UNITS;
                        break;
                    }
                    "nobuildings" | "structures" => rules |= VictoryType::NO_BUILDINGS,
                    "nounits" | "armies" => rules |= VictoryType::NO_UNITS,
                    _ => {}
                }
            }

            if saw_token {
                if rules.is_empty() {
                    Some(VictoryType::NO_BUILDINGS | VictoryType::NO_UNITS)
                } else {
                    Some(rules)
                }
            } else {
                None
            }
        }
        ConfigValue::Boolean(_) | ConfigValue::Integer(_) | ConfigValue::Float(_) => {
            Some(VictoryType::from_requirements(
                read_bool(Some(value), true),
                read_bool(Some(value), true),
            ))
        }
        _ => None,
    }
}

fn campaign_victory_override(
    map_name: &str,
    campaign_context: Option<&crate::save_load::CampaignMapContext>,
) -> Option<VictoryType> {
    if map_name.is_empty() {
        return None;
    }
    campaign_context?
        .victory_rule_candidates
        .iter()
        .find_map(|rule| parse_victory_keyword(rule))
}

fn parse_victory_keyword(keyword: &str) -> Option<VictoryType> {
    match keyword.trim().to_lowercase().as_str() {
        "annihilation" | "default" | "standard" => {
            Some(VictoryType::NO_BUILDINGS | VictoryType::NO_UNITS)
        }
        "nounits" | "units" | "armies" => Some(VictoryType::NO_UNITS),
        "nobuildings" | "structures" => Some(VictoryType::NO_BUILDINGS),
        "none" | "custom" => Some(VictoryType::empty()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{HostObjectStore, ObjectId, ThingTemplate};

    fn player(id: u32, team: Team, alliance: i32) -> Player {
        let mut p = Player::new(id, team, &format!("P{id}"), id == 0);
        p.default_team_id = Some(id + 1);
        p.alliance_team = alliance;
        p.is_alive = true;
        p.resources.supplies = 5_000;
        p
    }

    fn obj(id: u32, owner: u32, team: Team, kinds: &[KindOf]) -> (ObjectId, Object) {
        let mut tpl = ThingTemplate::new(&format!("T{id}"));
        tpl.set_health(100.0);
        for k in kinds {
            tpl.add_kind_of(*k);
        }
        let oid = ObjectId(id);
        let mut o = Object::new(tpl, oid, team);
        o.owner_player_id = Some(owner);
        (oid, o)
    }

    fn store_objects<const N: usize>(
        entries: [(ObjectId, Object); N],
    ) -> HostObjectStore {
        let mut objects = HostObjectStore::new();
        for (id, object) in entries {
            objects.admit(id, object);
        }
        objects
    }

    fn evaluate_test(
        vc: &mut VictoryConditions,
        players: &game_engine::common::fast_hash::FxHashMap<u32, Player>,
        objects: crate::game_logic::HostObjectRead<'_>,
        frame: u32,
        mode: GameMode,
    ) -> Option<VictoryCondition> {
        evaluate_test_with_templates(vc, players, objects, frame, mode, &HashMap::new())
    }

    fn evaluate_test_with_templates(
        vc: &mut VictoryConditions,
        players: &game_engine::common::fast_hash::FxHashMap<u32, Player>,
        objects: crate::game_logic::HostObjectRead<'_>,
        frame: u32,
        mode: GameMode,
        identities: &HashMap<u32, PlayerTemplateIdentity>,
    ) -> Option<VictoryCondition> {
        evaluate_host_victory_with_factory(
            vc, players, objects, frame, mode, identities, None, None,
        )
    }

    #[test]
    fn alliance_projection_uses_slot_team_not_faction() {
        let mut vc = VictoryConditions::new();
        let mut players = game_engine::common::fast_hash::FxHashMap::default();
        players.insert(0, player(0, Team::USA, 1));
        players.insert(1, player(1, Team::USA, 2));
        let objects = store_objects([
            obj(1, 0, Team::USA, &[KindOf::Infantry]),
            obj(2, 1, Team::USA, &[KindOf::Infantry]),
        ]);
        assert!(
            evaluate_test(&mut vc, &players, objects.read(), 10, GameMode::Skirmish).is_none(),
            "USA-vs-USA with different alliance_team must continue"
        );

        let mut mixed = game_engine::common::fast_hash::FxHashMap::default();
        mixed.insert(0, player(0, Team::USA, 7));
        mixed.insert(1, player(1, Team::China, 7));
        mixed.insert(2, player(2, Team::GLA, 8));
        let objs = store_objects([
            obj(3, 0, Team::USA, &[KindOf::Infantry]),
            obj(4, 1, Team::China, &[KindOf::Infantry]),
        ]);
        // GLA has no army -> defeated; USA+China share alliance 7 -> win.
        let outcome = evaluate_test(&mut vc, &mixed, objs.read(), 11, GameMode::Skirmish);
        assert!(
            matches!(outcome, Some(VictoryCondition::Winner(_))),
            "mixed-faction 2v1 with shared alliance_team must end, got {outcome:?}"
        );
        assert!(host_is_local_allied_victory(&vc, &mixed, None, Some(0)));
    }

    #[test]
    fn scripted_get_relationship_overrides_slot_team() {
        use game_engine::common::game_common::Relationship;
        let mut vc = VictoryConditions::new();
        let mut allies = game_engine::common::fast_hash::FxHashMap::default();
        let mut usa = player(0, Team::USA, 1);
        let mut gla = player(1, Team::GLA, 2);
        usa.set_map_relationship(1, Relationship::Allies);
        gla.set_map_relationship(0, Relationship::Allies);
        allies.insert(0, usa);
        allies.insert(1, gla);
        let objects = store_objects([
            obj(1, 0, Team::USA, &[KindOf::Infantry]),
            obj(2, 1, Team::GLA, &[KindOf::Infantry]),
        ]);
        let outcome = evaluate_test(&mut vc, &allies, objects.read(), 12, GameMode::Skirmish);
        assert!(
            matches!(outcome, Some(VictoryCondition::Winner(_))),
            "mutual PLAYER_RELATES Allies must be one alliance, got {outcome:?}"
        );
        assert!(host_is_local_allied_victory(&vc, &allies, None, Some(0)));

        let mut ffa = game_engine::common::fast_hash::FxHashMap::default();
        let mut usa = player(0, Team::USA, 7);
        let mut china = player(1, Team::China, 7);
        usa.set_map_relationship(1, Relationship::Enemies);
        china.set_map_relationship(0, Relationship::Enemies);
        ffa.insert(0, usa);
        ffa.insert(1, china);
        assert!(
            matches!(
                evaluate_test(&mut vc, &ffa, objects.read(), 13, GameMode::Skirmish),
                Some(VictoryCondition::Winner(_))
            ),
            "a post-latch scripted alliance break must not reopen the victory scan"
        );
        for id in [0, 1] {
            assert!(
                host_is_local_allied_victory(&vc, &ffa, None, Some(id)),
                "living player {id} remains a winner after the scripted alliance break"
            );
        }

        let mut ffa_vc = VictoryConditions::new();
        assert!(
            evaluate_test(&mut ffa_vc, &ffa, objects.read(), 13, GameMode::Skirmish).is_none(),
            "scripted Enemies on the same slot team must not share victory before the latch"
        );
    }

    #[test]
    fn scripted_team_override_allies_counts_for_victory() {
        use game_engine::common::game_common::Relationship;
        let mut vc = VictoryConditions::new();
        let mut allies = game_engine::common::fast_hash::FxHashMap::default();
        let mut usa = player(0, Team::USA, 1);
        let mut gla = player(1, Team::GLA, 2);
        usa.set_map_relationship(1, Relationship::Enemies);
        gla.set_map_relationship(0, Relationship::Enemies);
        usa.set_team_relationship_override(2, Relationship::Allies);
        gla.set_team_relationship_override(1, Relationship::Allies);
        allies.insert(0, usa);
        allies.insert(1, gla);
        let objects = store_objects([
            obj(1, 0, Team::USA, &[KindOf::Infantry]),
            obj(2, 1, Team::GLA, &[KindOf::Infantry]),
        ]);
        let outcome = evaluate_test(&mut vc, &allies, objects.read(), 14, GameMode::Skirmish);
        assert!(
            matches!(outcome, Some(VictoryCondition::Winner(_))),
            "mutual PLAYER_SET_OVERRIDE_RELATION_TO_TEAM Allies must be one alliance, got {outcome:?}"
        );
        assert!(host_is_local_allied_victory(&vc, &allies, None, Some(0)));

        let mut one_way = game_engine::common::fast_hash::FxHashMap::default();
        let mut usa = player(0, Team::USA, 1);
        let gla = player(1, Team::GLA, 2);
        usa.set_team_relationship_override(2, Relationship::Allies);
        one_way.insert(0, usa);
        one_way.insert(1, gla);
        let mut one_way_vc = VictoryConditions::new();
        assert!(
            evaluate_test(&mut one_way_vc, &one_way, objects.read(), 15, GameMode::Skirmish).is_none(),
            "one-way PLAYER_SET_OVERRIDE_RELATION_TO_TEAM must not share victory before the latch"
        );
    }

    #[test]
    fn playable_projection_ignores_slot_names_but_not_civilian_template_identity() {
        let mut vc = VictoryConditions::new();
        let mut named = player(0, Team::USA, 1);
        named.name = "CivilianCrusherObserver".into();
        let mut players = game_engine::common::fast_hash::FxHashMap::default();
        players.insert(0, named);
        players.insert(1, player(1, Team::GLA, 2));
        let objects = store_objects([
            obj(1, 0, Team::USA, &[KindOf::Infantry]),
            obj(2, 1, Team::GLA, &[KindOf::Infantry]),
        ]);
        assert!(
            evaluate_test(&mut vc, &players, objects.read(), 12, GameMode::Skirmish).is_none(),
            "a living army named Civilian/Observer still counts in cachePlayerPtrs"
        );

        let mut civilian_idents = HashMap::new();
        if let Some(ident) = PlayerTemplateIdentity::from_exact_name("FactionCivilian") {
            civilian_idents.insert(0, ident);
        }
        if !civilian_idents.is_empty() {
            let outcome = evaluate_test_with_templates(
                &mut vc,
                &players,
                objects.read(),
                13,
                GameMode::Skirmish,
                &civilian_idents,
            );
            assert!(
                matches!(outcome, Some(VictoryCondition::Winner(1))),
                "FactionCivilian template identity is excluded, got {outcome:?}"
            );
        }
    }

    #[test]
    fn host_projection_preserves_core_annihilation_facts() {
        let mut vc = VictoryConditions::new();
        vc.set_victory_conditions(VictoryType::NO_BUILDINGS);
        let mut players = game_engine::common::fast_hash::FxHashMap::default();
        players.insert(0, player(0, Team::USA, 1));
        players.insert(1, player(1, Team::GLA, 2));
        let objects = store_objects([
            obj(
                1,
                0,
                Team::USA,
                &[KindOf::Structure, KindOf::MpCountForVictory],
            ),
            obj(2, 1, Team::GLA, &[KindOf::Structure]),
        ]);
        let outcome = evaluate_test(&mut vc, &players, objects.read(), 4, GameMode::Skirmish);
        assert!(
            matches!(outcome, Some(VictoryCondition::Winner(0))),
            "wall-only STRUCTURE without MP_COUNT must not stall, got {outcome:?}"
        );
        assert!(vc.take_pending_kills().contains(&1));
    }

    #[test]
    fn host_projection_excludes_inert_objects_from_annihilation() {
        let mut vc = VictoryConditions::new();
        let mut players = game_engine::common::fast_hash::FxHashMap::default();
        players.insert(0, player(0, Team::USA, 1));
        players.insert(1, player(1, Team::GLA, 2));
        let objects = store_objects([
            obj(1, 0, Team::USA, &[KindOf::Infantry]),
            obj(2, 1, Team::GLA, &[KindOf::Inert]),
        ]);
        let outcome = evaluate_test(
            &mut vc,
            &players,
            objects.read(),
            5,
            GameMode::Skirmish,
        );
        assert!(
            matches!(outcome, Some(VictoryCondition::Winner(0))),
            "KINDOF_INERT radiation must not stall annihilation, got {outcome:?}"
        );
    }

    #[test]
    fn campaign_and_shell_do_not_evaluate() {
        let mut vc = VictoryConditions::new();
        let mut players = game_engine::common::fast_hash::FxHashMap::default();
        players.insert(0, player(0, Team::USA, 1));
        players.insert(1, player(1, Team::GLA, 2));
        let objects = store_objects([obj(1, 0, Team::USA, &[KindOf::Infantry])]);
        assert!(
            evaluate_test(&mut vc, &players, objects.read(), 3, GameMode::SinglePlayer).is_none()
        );
        assert!(evaluate_test(&mut vc, &players, objects.read(), 3, GameMode::Shell).is_none());
        assert!(vc.peek_defeat_events().is_empty());
    }

    #[test]
    fn early_frame_defeat_marks_and_kills_without_announce() {
        // C++ VictoryConditions.cpp:168-196 — frames 0-1 still set
        // m_isDefeated + killPlayer; HUD/reveal/audio wait for frame > 1.
        let mut players = game_engine::common::fast_hash::FxHashMap::default();
        players.insert(0, player(0, Team::USA, 1));
        players.insert(1, player(1, Team::GLA, 2));
        let objects = store_objects([obj(1, 0, Team::USA, &[KindOf::Infantry])]);

        for frame in [0u32, 1] {
            let mut vc = VictoryConditions::new();
            let outcome = evaluate_test(
                &mut vc,
                &players,
                objects.read(),
                frame,
                GameMode::Skirmish,
            );
            assert!(
                matches!(outcome, Some(VictoryCondition::Winner(0))),
                "frame {frame} still ends the match, got {outcome:?}"
            );
            assert!(
                vc.peek_defeat_events().is_empty(),
                "frame {frame} must not emit GUI:PlayerHasBeenDefeated"
            );
            assert!(
                vc.take_pending_kills().contains(&1),
                "frame {frame} still killPlayer()s the army-less side"
            );
        }

        let mut sticky = VictoryConditions::new();
        evaluate_test(&mut sticky, &players, objects.read(), 0, GameMode::Skirmish);
        assert!(sticky.peek_defeat_events().is_empty());
        let _ = sticky.take_pending_kills();
        evaluate_test(&mut sticky, &players, objects.read(), 8, GameMode::Skirmish);
        assert!(
            sticky.peek_defeat_events().is_empty(),
            "already-marked start-empty side stays silent after frame > 1"
        );
    }
}
