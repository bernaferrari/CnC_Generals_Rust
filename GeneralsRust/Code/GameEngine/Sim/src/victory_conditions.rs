//! Victory-condition evaluation for skirmish and multiplayer-style matches.
//!
//! Mirrors `GeneralsMD/Code/GameEngine/Source/GameLogic/ScriptEngine/VictoryConditions.cpp`.
//! The owning host projects its players, objects, template bindings, and team
//! relationships into the plain input types in this module; this module owns the
//! defeat/alliance judgment and its latch state. Victory state is deliberately
//! runtime-only, matching C++: it is not part of save-game Xfer.

use crate::kind_of::{KindOf, KindOfSet};
use bitflags::bitflags;
use generals_game_domain::Team;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

bitflags! {
    /// Multiplayer victory condition bitflags (see C++ VictoryType enum).
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub struct VictoryType: u32 {
        const NO_BUILDINGS = 1 << 0;
        const NO_UNITS = 1 << 1;
    }
}

impl Default for VictoryType {
    fn default() -> Self {
        Self::NO_BUILDINGS | Self::NO_UNITS
    }
}

impl VictoryType {
    pub fn from_requirements(require_units: bool, require_buildings: bool) -> Self {
        let mut flags = VictoryType::empty();
        if require_units {
            flags |= VictoryType::NO_UNITS;
        }
        if require_buildings {
            flags |= VictoryType::NO_BUILDINGS;
        }
        flags
    }

    pub fn requires_units(self) -> bool {
        self.contains(VictoryType::NO_UNITS)
    }

    pub fn requires_buildings(self) -> bool {
        self.contains(VictoryType::NO_BUILDINGS)
    }
}

/// Game-mode projection needed by VictoryConditions. This mirrors the host
/// mode order but deliberately contains no other host state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VictoryGameMode {
    SinglePlayer,
    Skirmish,
    Multiplayer,
    Replay,
    Internet,
    Lan,
    Shell,
    None,
}

/// C++ `TheRecorder->isMultiplayer()`: skirmish / network / replay of those.
/// Campaign (`GAME_SINGLE_PLAYER`) and shell never run this evaluator.
pub fn is_multiplayer_or_skirmish_victory(mode: VictoryGameMode) -> bool {
    matches!(
        mode,
        VictoryGameMode::Skirmish
            | VictoryGameMode::Multiplayer
            | VictoryGameMode::Lan
            | VictoryGameMode::Internet
            | VictoryGameMode::Replay
    )
}

/// Result of one completed victory evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VictoryCondition {
    Winner(u32),
    Draw,
}

/// Plain player input consumed by victory judgment.
///
/// `playable` is the host-resolved PlayerTemplate fact only: false for an
/// unresolved, observer, or `FactionCivilian` template. Neutral-team and
/// observer exclusion remains in this module so the C++ `cachePlayerPtrs`
/// decision is not duplicated by the host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct VictoryPlayerView {
    pub id: u32,
    pub team: Team,
    pub is_observer: bool,
    pub playable: bool,
}

impl VictoryPlayerView {
    pub fn new(id: u32, team: Team, is_observer: bool, playable: bool) -> Self {
        Self {
            id,
            team,
            is_observer,
            playable,
        }
    }
}

/// Plain object input used by the host while constructing an army census.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct VictoryObjectView {
    pub owner_player_id: Option<u32>,
    pub team: Team,
    pub kind_of: KindOfSet,
    pub is_alive: bool,
}

impl VictoryObjectView {
    pub fn new(
        owner_player_id: Option<u32>,
        team: Team,
        kind_of: KindOfSet,
        is_alive: bool,
    ) -> Self {
        Self {
            owner_player_id,
            team,
            kind_of,
            is_alive,
        }
    }
}

/// Per-player army facts consumed by `VictoryConditions::is_defeated`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VictoryArmyCensus {
    pub has_units: bool,
    pub has_structures: bool,
    pub has_any_objects: bool,
}

impl VictoryArmyCensus {
    /// Fold one object into the census with the same classification order as
    /// the C++ Team queries. Returns true when all facts are already known.
    pub fn observe_object(
        &mut self,
        obj: &VictoryObjectView,
        player: &VictoryPlayerView,
        unique_team_owner: Option<u32>,
    ) -> bool {
        if !object_belongs_to_player(obj, player, unique_team_owner) || !obj.is_alive {
            return self.is_complete();
        }

        self.observe_live_object(obj)
    }

    fn observe_live_object(&mut self, obj: &VictoryObjectView) -> bool {
        self.has_any_objects |= counts_as_any_object(obj);
        self.has_structures |= counts_as_victory_building(obj);
        self.has_units |= counts_as_unit(obj);
        self.is_complete()
    }

    /// Fold a host's live object stream once. Only playable slots participate in
    /// the early exit. Never guess an owner in a same-faction mirror match.
    pub fn for_players(
        players: &[VictoryPlayerView],
        objects: impl IntoIterator<Item = VictoryObjectView>,
    ) -> HashMap<u32, Self> {
        let mut armies: HashMap<_, _> = players
            .iter()
            .filter(|player| is_playable_victory_player(player))
            .map(|player| (player.id, Self::default()))
            .collect();
        let mut incomplete = armies.len();
        if incomplete == 0 {
            return armies;
        }
        let usa = unique_faction_owner(players, Team::USA);
        let china = unique_faction_owner(players, Team::China);
        let gla = unique_faction_owner(players, Team::GLA);
        for object in objects {
            if !object.is_alive {
                continue;
            }
            let owner = object.owner_player_id.or(match object.team {
                Team::USA => usa,
                Team::China => china,
                Team::GLA => gla,
                Team::Neutral => None,
            });
            let Some(army) = owner.and_then(|id| armies.get_mut(&id)) else {
                continue;
            };
            if !army.is_complete() && army.observe_live_object(&object) {
                incomplete -= 1;
                if incomplete == 0 {
                    break;
                }
            }
        }
        armies
    }

    pub fn is_complete(self) -> bool {
        self.has_units && self.has_structures && self.has_any_objects
    }
}

fn object_kind_contains(obj: &VictoryObjectView, kind: KindOf) -> bool {
    obj.kind_of.contains(&kind)
}

/// Ownership attribution used by the census. Explicit `owner_player_id` wins;
/// otherwise an unowned faction object counts only when exactly one playable
/// player owns that faction team.
pub fn object_belongs_to_player(
    obj: &VictoryObjectView,
    player: &VictoryPlayerView,
    unique_team_owner: Option<u32>,
) -> bool {
    match obj.owner_player_id {
        Some(owner) => owner == player.id,
        None => unique_team_owner == Some(player.id) && obj.team == player.team,
    }
}

/// C++ `Team::hasAnyBuildings(KINDOF_MP_COUNT_FOR_VICTORY)` — STRUCTURE is
/// forced on the mask; walls without the victory bit do not stall a match.
pub fn counts_as_victory_building(obj: &VictoryObjectView) -> bool {
    object_kind_contains(obj, KindOf::Structure)
        && object_kind_contains(obj, KindOf::MpCountForVictory)
}

/// C++ `Team::hasAnyUnits`: not structure, not projectile, not mine.
pub fn counts_as_unit(obj: &VictoryObjectView) -> bool {
    !object_kind_contains(obj, KindOf::Structure)
        && !object_kind_contains(obj, KindOf::Projectile)
        && !object_kind_contains(obj, KindOf::Mine)
}

/// C++ `Team::hasAnyObjects`: skip projectiles, mines, and inert
/// (radiation fields stay living so ambulances can attack them).
pub fn counts_as_any_object(obj: &VictoryObjectView) -> bool {
    !object_kind_contains(obj, KindOf::Projectile)
        && !object_kind_contains(obj, KindOf::Mine)
        && !object_kind_contains(obj, KindOf::Inert)
}

/// C++ `VictoryConditions::cachePlayerPtrs`: Neutral pointer, template-less
/// after a failed resolve, `FactionCivilian` template identity, and
/// `isPlayerObserver()`. Slot display names are never consulted.
pub fn is_playable_victory_player(player: &VictoryPlayerView) -> bool {
    player.team != Team::Neutral && !player.is_observer && player.playable
}

/// Find the sole playable owner of a non-neutral faction team. If zero or
/// multiple playable players share that faction, unowned team objects are not
/// attributed to anyone.
pub fn unique_faction_owner(players: &[VictoryPlayerView], team: Team) -> Option<u32> {
    if team == Team::Neutral {
        return None;
    }
    let mut found = None;
    for player in players {
        if player.team != team || !is_playable_victory_player(player) {
            continue;
        }
        if found.is_some() {
            return None;
        }
        found = Some(player.id);
    }
    found
}

/// Precomputed mutual-alliance input. A pair is present only when the host
/// has already applied the C++ two-directional `areAllies` relationship rule.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VictoryAllianceInput {
    mutual_allies: BTreeSet<(u32, u32)>,
}

impl VictoryAllianceInput {
    pub fn new() -> Self {
        Self::default()
    }

    /// Insert a mutual alliance. The normalized pair keeps lookup independent
    /// of insertion direction; self-alliance is not a relationship edge.
    pub fn insert_mutual(&mut self, a: u32, b: u32) {
        if a == b {
            return;
        }
        self.mutual_allies.insert((a.min(b), a.max(b)));
    }

    /// C++ `VictoryConditions::areAllies` after the host has resolved the
    /// directional relationships: mutual ALLIES and not the same player.
    pub fn are_allies(&self, a: u32, b: u32) -> bool {
        a != b && self.mutual_allies.contains(&(a.min(b), a.max(b)))
    }

    pub fn is_empty(&self) -> bool {
        self.mutual_allies.is_empty()
    }
}

/// Complete frozen input for one victory evaluation. Player order is the
/// host's slot order; evaluation preserves that order for defeat events.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VictoryProjection {
    pub players: Vec<VictoryPlayerView>,
    pub armies: HashMap<u32, VictoryArmyCensus>,
    pub allies: VictoryAllianceInput,
}

impl VictoryProjection {
    pub fn player(&self, id: u32) -> Option<&VictoryPlayerView> {
        self.players.iter().find(|player| player.id == id)
    }
}

fn player_view(players: &[VictoryPlayerView], id: u32) -> Option<&VictoryPlayerView> {
    players.iter().find(|player| player.id == id)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AllianceState {
    Active,
    AlliedVictory,
    AlliedDefeat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AllianceNotification {
    pub player_id: u32,
    pub state: AllianceState,
}

/// Runtime owner of C++ VictoryConditions state. This type is serde-capable
/// so host diagnostics/tests can snapshot it, but production save/load must
/// not serialize it: the original subsystem has no Xfer block.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VictoryConditions {
    config: VictoryType,
    defeated_players: BTreeSet<u32>,
    end_frame: Option<u32>,
    defeat_events: Vec<u32>,
    alliance_states: BTreeMap<u32, AllianceState>,
    alliance_events: Vec<AllianceNotification>,
    /// C++ `m_singleAllianceRemaining`: once zero or one living alliances are
    /// observed, the match-end latch is never recomputed or cleared until reset.
    single_alliance_remaining: bool,
    /// Rust's host-facing outcome projection captured when the C++ latch was
    /// first set. C++ itself stores no winner; this only preserves the result
    /// of the transition for `evaluate` callers.
    latched_outcome: Option<VictoryCondition>,
    pending_kills: Vec<u32>,
    /// Only the PlayerTemplate eligibility is frozen. Observer and Team
    /// state still come from the receiving roster at query time.
    #[serde(default)]
    excluded_templates: BTreeSet<u32>,
}

impl Default for VictoryConditions {
    fn default() -> Self {
        Self::new()
    }
}

impl VictoryConditions {
    pub fn new() -> Self {
        Self {
            config: VictoryType::default(),
            defeated_players: BTreeSet::new(),
            end_frame: None,
            defeat_events: Vec::new(),
            alliance_states: BTreeMap::new(),
            alliance_events: Vec::new(),
            single_alliance_remaining: false,
            latched_outcome: None,
            pending_kills: Vec::new(),
            excluded_templates: BTreeSet::new(),
        }
    }

    pub fn reset(&mut self) {
        self.defeated_players.clear();
        self.end_frame = None;
        self.config = VictoryType::default();
        self.defeat_events.clear();
        self.alliance_states.clear();
        self.alliance_events.clear();
        self.single_alliance_remaining = false;
        self.latched_outcome = None;
        self.pending_kills.clear();
        self.excluded_templates.clear();
    }

    pub fn set_victory_conditions(&mut self, config: VictoryType) {
        self.config = config;
    }

    pub fn victory_type(&self) -> VictoryType {
        self.config
    }

    pub fn end_frame(&self) -> Option<u32> {
        self.end_frame
    }

    /// C++ cachePlayerPtrs excludes unresolved, civilian and observer
    /// templates. Missing bindings keep the host's permissive fallback.
    pub fn template_playable(&self, player: u32) -> bool {
        !self.excluded_templates.contains(&player)
    }

    /// C++ `VictoryConditions::update` with all host-owned lookups projected
    /// into `projection` by the driving world.
    pub fn evaluate(
        &mut self,
        projection: &VictoryProjection,
        frame: u32,
        game_mode: VictoryGameMode,
    ) -> Option<VictoryCondition> {
        self.excluded_templates.clear();
        self.excluded_templates.extend(
            projection.players.iter().filter(|p| !p.playable).map(|p| p.id),
        );
        // C++ VictoryConditions.cpp:125 — early-return unless isMultiplayer.
        if !is_multiplayer_or_skirmish_victory(game_mode) {
            return None;
        }
        if projection.players.is_empty() {
            return None;
        }

        let mut living_players = Vec::new();

        for player in &projection.players {
            if !is_playable_victory_player(player) {
                continue;
            }

            let player_id = player.id;
            if self.defeated_players.contains(&player_id) {
                continue;
            }

            let state = projection
                .armies
                .get(&player_id)
                .copied()
                .unwrap_or_default();
            if self.is_defeated(state) {
                if self.defeated_players.insert(player_id) {
                    // C++ VictoryConditions.cpp:168-196 — mark m_isDefeated and
                    // killPlayer even on frames 0-1. Reveal / GUI message /
                    // GUIMessageReceived only when TheGameLogic->getFrame() > 1
                    // so army-less start sides stay silent (leftover
                    // impl_update.rs:1474).
                    if frame > 1 {
                        self.defeat_events.push(player_id);
                    }
                    self.pending_kills.push(player_id);
                }
                continue;
            }

            living_players.push(player_id);
        }

        if !self.single_alliance_remaining {
            // The host supplies slot order. Selecting the lowest ID also keeps
            // direct, unordered simulation inputs deterministic without sorting.
            let outcome = match living_players.iter().copied().min() {
                None => Some(VictoryCondition::Draw),
                Some(first) if living_players.iter().all(|&other| {
                    other == first || projection.allies.are_allies(first, other)
                }) => Some(VictoryCondition::Winner(first)),
                Some(_) => None,
            };
            if outcome.is_some() {
                self.single_alliance_remaining = true;
                self.end_frame = Some(frame);
                self.latched_outcome = outcome;
            }
        }
        self.refresh_alliance_states(&projection.players, &projection.allies);

        self.latched_outcome
    }

    /// C++ `VictoryConditions::isLocalAlliedVictory`, using the receiving
    /// session's selected local player.
    pub fn is_local_allied_victory(
        &self,
        players: &[VictoryPlayerView],
        allies: &VictoryAllianceInput,
        local_player_id: Option<u32>,
    ) -> bool {
        local_player_id
            .and_then(|id| player_view(players, id))
            .is_some_and(|player| self.has_achieved_victory(players, allies, player))
    }

    /// C++ `VictoryConditions::hasAchievedVictory` after the end latch: scan
    /// the living victory players and test identity/current alliance against
    /// the queried player. Because identity is tested first, every living
    /// playable player remains a winner even if a later diplomacy change
    /// breaks the alliance that originally ended the match.
    fn has_achieved_victory(
        &self,
        players: &[VictoryPlayerView],
        allies: &VictoryAllianceInput,
        player: &VictoryPlayerView,
    ) -> bool {
        if !self.single_alliance_remaining || !is_playable_victory_player(player) {
            return false;
        }
        players.iter().any(|living| {
            is_playable_victory_player(living)
                && !self.defeated_players.contains(&living.id)
                && (living.id == player.id || allies.are_allies(living.id, player.id))
        })
    }

    /// C++ `m_singleAllianceRemaining`: latched end-of-match state.
    pub fn is_single_alliance_remaining(&self) -> bool {
        self.single_alliance_remaining
    }

    /// C++ `VictoryConditions::isLocalAlliedDefeat`.
    pub fn is_local_allied_defeat(
        &self,
        players: &[VictoryPlayerView],
        allies: &VictoryAllianceInput,
        local_player_id: Option<u32>,
    ) -> bool {
        self.local_alliance_result(players, allies, local_player_id).1
    }

    /// Report victory and defeat together without repeating the alliance scan.
    pub fn local_alliance_result(
        &self,
        players: &[VictoryPlayerView],
        allies: &VictoryAllianceInput,
        local_player_id: Option<u32>,
    ) -> (bool, bool) {
        if !self.is_single_alliance_remaining() {
            return (false, false);
        }
        // C++ observers return m_singleAllianceRemaining for defeat. The
        // winning census already excludes observers and uncached local slots.
        let won = self.is_local_allied_victory(players, allies, local_player_id);
        (won, !won)
    }

    /// Receiving VictoryConditions is the sole defeat-status owner.
    pub fn is_player_defeated(&self, player_id: u32) -> bool {
        self.defeated_players.contains(&player_id)
    }

    pub fn local_player_defeated(
        &self,
        players: &[VictoryPlayerView],
        local_player_id: Option<u32>,
    ) -> bool {
        local_player_id
            .and_then(|id| player_view(players, id))
            .is_some_and(|player| !player.is_observer && self.is_player_defeated(player.id))
    }

    /// C++ `VictoryConditions::hasSinglePlayerBeenDefeated` for a census that
    /// the host constructed at its object-authority boundary.
    pub fn has_single_player_been_defeated(&self, state: VictoryArmyCensus) -> bool {
        self.is_defeated(state)
    }

    fn is_defeated(&self, state: VictoryArmyCensus) -> bool {
        match (
            self.config.contains(VictoryType::NO_UNITS),
            self.config.contains(VictoryType::NO_BUILDINGS),
        ) {
            (true, true) => !state.has_any_objects,
            (true, false) => !state.has_units,
            (false, true) => !state.has_structures,
            (false, false) => false,
        }
    }

    pub fn peek_defeat_events(&self) -> &[u32] {
        &self.defeat_events
    }

    pub fn take_defeat_events(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.defeat_events)
    }

    pub fn take_pending_kills(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.pending_kills)
    }

    pub fn peek_alliance_events(&self) -> &[AllianceNotification] {
        &self.alliance_events
    }

    pub fn take_alliance_events(&mut self) -> Vec<AllianceNotification> {
        std::mem::take(&mut self.alliance_events)
    }

    fn refresh_alliance_states(
        &mut self,
        players: &[VictoryPlayerView],
        allies: &VictoryAllianceInput,
    ) {
        for player in players {
            if !is_playable_victory_player(player) {
                continue;
            }
            let player_id = player.id;
            let new_state = if !self.single_alliance_remaining {
                AllianceState::Active
            } else if self.has_achieved_victory(players, allies, player) {
                AllianceState::AlliedVictory
            } else {
                AllianceState::AlliedDefeat
            };
            let previous = self
                .alliance_states
                .insert(player_id, new_state)
                .unwrap_or(AllianceState::Active);
            if previous != new_state {
                self.alliance_events.push(AllianceNotification {
                    player_id,
                    state: new_state,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(id: u32, team: Team) -> VictoryPlayerView {
        VictoryPlayerView::new(id, team, false, true)
    }

    fn observer(id: u32) -> VictoryPlayerView {
        VictoryPlayerView::new(id, Team::Neutral, true, false)
    }

    fn kinds(kinds: &[KindOf]) -> KindOfSet {
        let mut set = KindOfSet::new();
        for kind in kinds {
            set.insert(*kind);
        }
        set
    }

    fn object(
        owner_player_id: Option<u32>,
        team: Team,
        kind_of: &[KindOf],
    ) -> VictoryObjectView {
        VictoryObjectView::new(owner_player_id, team, kinds(kind_of), true)
    }

    fn census_for(
        players: &[VictoryPlayerView],
        objects: &[VictoryObjectView],
        player_id: u32,
    ) -> VictoryArmyCensus {
        let player = player_view(players, player_id).expect("player view");
        let unique_owner = unique_faction_owner(players, player.team);
        let mut census = VictoryArmyCensus::default();
        for obj in objects {
            if census.observe_object(obj, player, unique_owner) {
                break;
            }
        }
        census
    }

    fn projection(
        players: Vec<VictoryPlayerView>,
        objects: &[VictoryObjectView],
        ally_pairs: &[(u32, u32)],
    ) -> VictoryProjection {
        let armies = VictoryArmyCensus::for_players(&players, objects.iter().copied());
        let mut allies = VictoryAllianceInput::new();
        for &(a, b) in ally_pairs {
            allies.insert_mutual(a, b);
        }
        VictoryProjection {
            players,
            armies,
            allies,
        }
    }

    fn evaluate_skirmish(
        conditions: &mut VictoryConditions,
        projection: &VictoryProjection,
        frame: u32,
    ) -> Option<VictoryCondition> {
        conditions.evaluate(projection, frame, VictoryGameMode::Skirmish)
    }

    #[test]
    fn victory_type_bit_layout_and_default_match_cpp() {
        assert_eq!(VictoryType::NO_BUILDINGS.bits(), 1);
        assert_eq!(VictoryType::NO_UNITS.bits(), 2);
        assert_eq!(VictoryType::default().bits(), 3);
        assert!(VictoryType::default().requires_units());
        assert!(VictoryType::default().requires_buildings());
        assert_eq!(
            VictoryType::from_requirements(true, false),
            VictoryType::NO_UNITS
        );
        assert_eq!(
            VictoryType::from_requirements(false, true),
            VictoryType::NO_BUILDINGS
        );
        assert!(VictoryType::from_requirements(false, false).is_empty());
    }

    #[test]
    fn early_frame_defeat_marks_and_kills_without_announce() {
        let players = vec![player(0, Team::USA), player(1, Team::GLA)];
        let objects = [object(Some(0), Team::USA, &[KindOf::Infantry])];
        let projection = projection(players, &objects, &[]);

        for frame in [0, 1] {
            let mut conditions = VictoryConditions::new();
            let outcome = evaluate_skirmish(&mut conditions, &projection, frame);
            assert_eq!(outcome, Some(VictoryCondition::Winner(0)));
            assert!(
                conditions.peek_defeat_events().is_empty(),
                "frame {frame} must not emit GUI:PlayerHasBeenDefeated"
            );
            assert!(
                conditions.take_pending_kills().contains(&1),
                "frame {frame} still killPlayer()s the army-less side"
            );
        }

        let mut late = VictoryConditions::new();
        assert_eq!(
            evaluate_skirmish(&mut late, &projection, 2),
            Some(VictoryCondition::Winner(0))
        );
        assert!(late.peek_defeat_events().contains(&1));
        assert!(late.take_pending_kills().contains(&1));

        // Frame-0 mark sticks; later ticks must not announce a start-empty side.
        let mut sticky = VictoryConditions::new();
        evaluate_skirmish(&mut sticky, &projection, 0);
        assert!(sticky.peek_defeat_events().is_empty());
        let _ = sticky.take_pending_kills();
        evaluate_skirmish(&mut sticky, &projection, 8);
        assert!(sticky.peek_defeat_events().is_empty());
    }

    #[test]
    fn end_frame_latches_on_first_single_alliance_frame() {
        let players = vec![player(0, Team::USA), player(1, Team::GLA)];
        let objects = [object(Some(0), Team::USA, &[KindOf::Infantry])];
        let projection = projection(players, &objects, &[]);
        let mut conditions = VictoryConditions::new();

        assert_eq!(
            evaluate_skirmish(&mut conditions, &projection, 10),
            Some(VictoryCondition::Winner(0))
        );
        assert_eq!(conditions.end_frame(), Some(10));
        evaluate_skirmish(&mut conditions, &projection, 12);
        assert_eq!(
            conditions.end_frame(),
            Some(10),
            "m_endFrame is latched before scripts can read later frames"
        );
    }

    #[test]
    fn draw_when_all_players_are_defeated_on_same_frame() {
        let players = vec![player(0, Team::USA), player(1, Team::GLA)];
        let projection = projection(players, &[], &[]);
        let mut conditions = VictoryConditions::new();

        assert_eq!(
            evaluate_skirmish(&mut conditions, &projection, 5),
            Some(VictoryCondition::Draw)
        );
        assert_eq!(conditions.end_frame(), Some(5));
        assert!(conditions.is_player_defeated(0));
        assert!(conditions.is_player_defeated(1));
        assert_eq!(conditions.take_defeat_events(), vec![0, 1]);
        assert_eq!(conditions.take_pending_kills(), vec![0, 1]);
    }

    #[test]
    fn single_alliance_wins_and_local_state_follows_precomputed_allies() {
        let players = vec![
            player(0, Team::USA),
            player(1, Team::China),
            player(2, Team::GLA),
        ];
        let objects = [
            object(Some(0), Team::USA, &[KindOf::Infantry]),
            object(Some(1), Team::China, &[KindOf::Vehicle]),
        ];
        let projection = projection(players, &objects, &[(0, 1)]);
        let mut conditions = VictoryConditions::new();

        assert_eq!(
            evaluate_skirmish(&mut conditions, &projection, 20),
            Some(VictoryCondition::Winner(0))
        );
        assert_eq!(conditions.end_frame(), Some(20));
        assert!(conditions.is_player_defeated(2));
        assert!(conditions.is_local_allied_victory(
            &projection.players,
            &projection.allies,
            Some(0)
        ));
        assert!(conditions.is_local_allied_victory(
            &projection.players,
            &projection.allies,
            Some(1)
        ));
        assert!(!conditions.is_local_allied_defeat(
            &projection.players,
            &projection.allies,
            Some(0)
        ));
        assert!(conditions.is_local_allied_defeat(
            &projection.players,
            &projection.allies,
            Some(2)
        ));
    }

    #[test]
    fn single_alliance_latch_survives_later_alliance_break() {
        let players = vec![
            player(0, Team::USA),
            player(1, Team::China),
            player(2, Team::GLA),
        ];
        let objects = [
            object(Some(0), Team::USA, &[KindOf::Infantry]),
            object(Some(1), Team::China, &[KindOf::Vehicle]),
        ];
        let allied_projection = projection(players.clone(), &objects, &[(0, 1)]);
        let mut conditions = VictoryConditions::new();

        assert_eq!(
            evaluate_skirmish(&mut conditions, &allied_projection, 20),
            Some(VictoryCondition::Winner(0))
        );

        // A scripted/diplomacy relationship change after the deciding frame is
        // invisible to C++ update's alliance scan: m_singleAllianceRemaining
        // is already true and is never rechecked.
        let split_projection = projection(players, &objects, &[]);
        assert_eq!(
            evaluate_skirmish(&mut conditions, &split_projection, 21),
            Some(VictoryCondition::Winner(0))
        );
        assert_eq!(conditions.end_frame(), Some(20));
        for id in [0, 1] {
            assert!(
                conditions.is_local_allied_victory(
                    &split_projection.players,
                    &split_projection.allies,
                    Some(id)
                ),
                "living player {id} remains a winner after the alliance split"
            );
            assert!(!conditions.is_local_allied_defeat(
                &split_projection.players,
                &split_projection.allies,
                Some(id)
            ));
        }
    }

    #[test]
    fn defeated_winning_ally_queries_through_living_ally() {
        let players = vec![
            player(0, Team::USA),
            player(1, Team::China),
            player(2, Team::GLA),
        ];
        let objects = [object(Some(0), Team::USA, &[KindOf::Infantry])];
        let allied_projection = projection(players.clone(), &objects, &[(0, 1)]);
        let mut conditions = VictoryConditions::new();
        assert_eq!(
            evaluate_skirmish(&mut conditions, &allied_projection, 30),
            Some(VictoryCondition::Winner(0))
        );

        // C++ hasAchievedVictory scans living players: dead player 1 is not a
        // winner by identity, but still wins through living allied player 0.
        assert!(conditions.is_local_allied_victory(
            &allied_projection.players,
            &allied_projection.allies,
            Some(1)
        ));

        // If that relationship later breaks, player 1 can no longer use the
        // living ally edge. Player 0 still wins by identity because the end
        // latch itself is never reopened.
        let split_projection = projection(players, &objects, &[]);
        evaluate_skirmish(&mut conditions, &split_projection, 31);
        assert!(!conditions.is_local_allied_victory(
            &split_projection.players,
            &split_projection.allies,
            Some(1)
        ));
        assert!(conditions.is_local_allied_defeat(
            &split_projection.players,
            &split_projection.allies,
            Some(1)
        ));
        assert!(conditions.is_local_allied_victory(
            &split_projection.players,
            &split_projection.allies,
            Some(0)
        ));
    }

    #[test]
    fn allied_defeat_is_false_while_multiple_alliances_remain() {
        let players = vec![
            player(0, Team::USA),
            player(1, Team::China),
            player(2, Team::GLA),
        ];
        let objects = [
            object(Some(0), Team::USA, &[KindOf::Infantry]),
            object(Some(1), Team::China, &[KindOf::Vehicle]),
            object(Some(2), Team::GLA, &[KindOf::Infantry]),
        ];
        let projection = projection(players, &objects, &[(0, 1)]);
        let mut conditions = VictoryConditions::new();

        assert_eq!(evaluate_skirmish(&mut conditions, &projection, 19), None);
        assert!(!conditions.is_local_allied_defeat(
            &projection.players,
            &projection.allies,
            Some(0)
        ));
        assert!(!conditions.is_local_allied_defeat(
            &projection.players,
            &projection.allies,
            Some(2)
        ));
    }

    #[test]
    fn observer_civilian_and_neutral_slots_are_not_victory_players() {
        let civilian_template_less = VictoryPlayerView::new(0, Team::USA, false, false);
        let players = vec![
            civilian_template_less,
            observer(1),
            player(2, Team::USA),
            player(3, Team::GLA),
            VictoryPlayerView::new(4, Team::Neutral, false, true),
        ];
        let objects = [
            object(Some(2), Team::USA, &[KindOf::Infantry]),
            object(Some(3), Team::GLA, &[KindOf::Infantry]),
        ];
        let projection = projection(players, &objects, &[]);
        let mut conditions = VictoryConditions::new();

        assert_eq!(evaluate_skirmish(&mut conditions, &projection, 7), None);
        assert!(conditions.take_pending_kills().is_empty());
        assert!(!conditions.is_player_defeated(0));
        assert!(!conditions.is_player_defeated(1));
        assert!(!conditions.is_player_defeated(4));
    }

    #[test]
    fn streamed_census_matches_individual_queries_and_stops_when_complete() {
        let players = [
            player(3, Team::USA),
            player(7, Team::USA),
            player(2, Team::GLA),
            observer(9),
        ];
        let building = [KindOf::Structure, KindOf::MpCountForVictory];
        let mut dead = object(Some(7), Team::USA, &building);
        dead.is_alive = false;
        let objects = [
            object(None, Team::USA, &building),
            object(Some(3), Team::GLA, &building),
            object(Some(3), Team::USA, &[KindOf::Infantry]),
            object(None, Team::GLA, &building),
            object(None, Team::GLA, &[KindOf::Inert]),
            object(Some(7), Team::USA, &[KindOf::Structure]),
            object(Some(7), Team::USA, &[KindOf::Mine]),
            dead,
        ];
        let armies = VictoryArmyCensus::for_players(&players, objects);
        for id in [3, 7, 2] {
            assert_eq!(armies[&id], census_for(&players, &objects, id));
        }
        assert!(!armies[&7].has_structures);
        assert!(!armies.contains_key(&9));
        let complete = objects
            .into_iter()
            .chain([
                object(Some(7), Team::USA, &building),
                object(Some(7), Team::USA, &[KindOf::Vehicle]),
            ])
            .chain(std::iter::from_fn(|| panic!("read beyond complete census")));
        let all = VictoryArmyCensus::for_players(&players, complete);
        assert!(all.values().all(|army| army.is_complete()));
    }

    #[test]
    fn template_filter_is_frozen_until_the_next_evaluation() {
        let mut conditions = VictoryConditions::new();
        let mut input = projection(vec![player(2, Team::USA)], &[], &[]);
        input.players[0].playable = false;
        evaluate_skirmish(&mut conditions, &input, 1);
        input.players[0].playable = true;
        assert!(!conditions.template_playable(2));
        evaluate_skirmish(&mut conditions, &input, 2);
        assert!(conditions.template_playable(2));
        input.players[0].playable = false;
        evaluate_skirmish(&mut conditions, &input, 3);
        conditions.reset();
        assert!(conditions.template_playable(2));
    }

    #[test]
    fn unique_team_owner_object_attribution_requires_one_playable_owner() {
        let one_owner = vec![player(0, Team::USA), player(1, Team::GLA)];
        let unowned_usa = object(None, Team::USA, &[KindOf::Infantry]);
        assert_eq!(unique_faction_owner(&one_owner, Team::USA), Some(0));
        let census = census_for(&one_owner, &[unowned_usa], 0);
        assert!(census.has_units);

        let twoowners = vec![
            player(0, Team::USA),
            player(1, Team::USA),
            player(2, Team::GLA),
        ];
        assert_eq!(unique_faction_owner(&twoowners, Team::USA), None);
        for id in [0, 1] {
            let census = census_for(&twoowners, &[unowned_usa], id);
            assert!(
                !census.has_units,
                "shared-faction unowned object must not feed player {id}"
            );
        }

        let explicitly_owned = object(Some(1), Team::USA, &[KindOf::Infantry]);
        let census = census_for(&twoowners, &[explicitly_owned], 1);
        assert!(
            census.has_units,
            "explicit owner_player_id wins over unique-team attribution"
        );
    }

    #[test]
    fn victory_building_requires_structure_and_mp_count_for_victory() {
        let wall = object(Some(1), Team::GLA, &[KindOf::Structure]);
        assert!(!counts_as_victory_building(&wall));
        assert!(!counts_as_unit(&wall));

        let command_center = object(
            Some(1),
            Team::GLA,
            &[KindOf::Structure, KindOf::MpCountForVictory],
        );
        assert!(counts_as_victory_building(&command_center));

        let players = vec![player(0, Team::USA), player(1, Team::GLA)];
        let objects = [
            object(
                Some(0),
                Team::USA,
                &[KindOf::Structure, KindOf::MpCountForVictory],
            ),
            wall,
        ];
        let projection = projection(players, &objects, &[]);
        let mut conditions = VictoryConditions::new();
        conditions.set_victory_conditions(VictoryType::NO_BUILDINGS);
        assert_eq!(
            evaluate_skirmish(&mut conditions, &projection, 4),
            Some(VictoryCondition::Winner(0)),
            "wall-only STRUCTURE without MP_COUNT must not stall"
        );
    }

    #[test]
    fn projectile_mine_and_inert_exclusions_match_team_queries() {
        for kind in [KindOf::Projectile, KindOf::Mine, KindOf::Inert] {
            let obj = object(Some(1), Team::GLA, &[kind]);
            assert!(!counts_as_any_object(&obj));
        }
        let infantry = object(Some(1), Team::GLA, &[KindOf::Infantry]);
        assert!(counts_as_unit(&infantry));
        assert!(counts_as_any_object(&infantry));
        let projectile = object(Some(1), Team::GLA, &[KindOf::Projectile]);
        assert!(!counts_as_unit(&projectile));
        let mine = object(Some(1), Team::GLA, &[KindOf::Mine]);
        assert!(!counts_as_unit(&mine));
    }

    #[test]
    fn empty_victory_flags_never_auto_defeat() {
        let players = vec![player(0, Team::USA), player(1, Team::GLA)];
        let objects = [object(Some(0), Team::USA, &[KindOf::Infantry])];
        let projection = projection(players, &objects, &[]);
        let mut conditions = VictoryConditions::new();
        conditions.set_victory_conditions(VictoryType::empty());

        assert_eq!(evaluate_skirmish(&mut conditions, &projection, 20), None);
        assert!(conditions.peek_defeat_events().is_empty());
        assert!(conditions.take_pending_kills().is_empty());
    }

    #[test]
    fn campaign_shell_and_none_do_not_evaluate() {
        let players = vec![player(0, Team::USA), player(1, Team::GLA)];
        let objects = [object(Some(0), Team::USA, &[KindOf::Infantry])];
        let projection = projection(players, &objects, &[]);
        let mut conditions = VictoryConditions::new();

        for mode in [
            VictoryGameMode::SinglePlayer,
            VictoryGameMode::Shell,
            VictoryGameMode::None,
        ] {
            assert_eq!(conditions.evaluate(&projection, 3, mode), None);
        }
        assert!(conditions.peek_defeat_events().is_empty());
    }

    #[test]
    fn serialization_orders_defeated_players_and_alliance_states() {
        let players = vec![
            player(5, Team::USA),
            player(1, Team::China),
            player(3, Team::GLA),
        ];
        let projection = projection(players, &[], &[]);
        let mut conditions = VictoryConditions::new();
        assert_eq!(
            evaluate_skirmish(&mut conditions, &projection, 5),
            Some(VictoryCondition::Draw)
        );
        let json = serde_json::to_string(&conditions).expect("serialize victory conditions");
        assert!(json.contains("\"defeated_players\":[1,3,5]"));
        assert!(json.contains(
            "\"alliance_states\":{\"1\":\"AlliedDefeat\",\"3\":\"AlliedDefeat\",\"5\":\"AlliedDefeat\"}"
        ));
    }
}
