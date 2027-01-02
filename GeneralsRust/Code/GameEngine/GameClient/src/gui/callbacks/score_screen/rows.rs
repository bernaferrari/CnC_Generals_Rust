//! The score table and the named replay copy.

use super::{ScoreScreenAcademySnapshot, ScoreScreenPlayerSnapshot};
use game_engine::common::game_common::Relationship;

const MAX_SLOTS: i32 = 8;

#[derive(Default)]
struct ScoreGather {
    total_money_earned: i32,
    total_money_spent: i32,
    total_units_destroyed: i32,
    total_units_built: i32,
    total_units_lost: i32,
    total_buildings_destroyed: i32,
    total_buildings_built: i32,
    total_buildings_lost: i32,
    side_icon: String,
}

pub struct Row {
    pub label: String,
    pub color: u32,
    pub icon: String,
    /// The seven retail columns, followed by total spending for economic comparisons.
    pub counters: Option<[i32; 8]>,
}

impl Row {
    fn player(player: &ScoreScreenPlayerSnapshot, generic: bool) -> Self {
        let score = &player.score_keeper;
        Self {
            label: if generic {
                "GUI:Player".into()
            } else {
                player.display_name.clone()
            },
            color: player.color_argb,
            icon: player.side_icon.clone(),
            counters: (!player.is_observer).then(|| {
                [
                    score.get_total_units_built(),
                    score.get_total_units_lost(),
                    score.get_total_units_destroyed(),
                    score.get_total_buildings_built(),
                    score.get_total_buildings_lost(),
                    score.get_total_buildings_destroyed(),
                    score.get_total_money_earned(),
                    score.get_total_money_spent(),
                ]
            }),
        }
    }
}

pub fn rows(snapshot: &ScoreScreenAcademySnapshot) -> Vec<Row> {
    let roster = snapshot.player_roster.as_deref().unwrap_or_default();
    if snapshot
        .replay_multiplayer
        .unwrap_or(snapshot.is_single_player != Some(true))
    {
        return ranked_snapshot_players(roster)
            .1
            .into_values()
            .rev()
            .map(|p| Row::player(p, false))
            .collect();
    }
    let Some(local) = roster.iter().find(|p| p.is_local).and_then(|p| {
        if p.is_observer {
            roster.iter().find(|p| p.is_human)
        } else {
            Some(p)
        }
    }) else {
        return Vec::new();
    };
    let mut rows = vec![Row::player(local, true)];
    for (label, score, color) in
        campaign_side_rows(roster, local, snapshot.is_single_player == Some(true))
    {
        rows.push(Row {
            label,
            color,
            icon: score.side_icon,
            counters: Some([
                score.total_units_built,
                score.total_units_lost,
                score.total_units_destroyed,
                score.total_buildings_built,
                score.total_buildings_lost,
                score.total_buildings_destroyed,
                score.total_money_earned,
                score.total_money_spent,
            ]),
        });
    }
    rows
}

pub fn save_replay(
    inputs: &crate::gui::replay_menu::ReplayMenuInputs,
    name: &str,
    overwrite: bool,
) -> std::io::Result<bool> {
    let name = name.trim();
    let invalid = || {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Choose a different replay name.",
        )
    };
    if name.is_empty()
        || name.ends_with('.')
        || name.eq_ignore_ascii_case(&inputs.last_replay_filename)
        || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || name.chars().any(char::is_control)
    {
        return Err(invalid());
    }
    let path = |name: &str| {
        inputs
            .replay_directory
            .join(format!("{}{}", name, inputs.replay_extension))
    };
    let target = path(name);
    if !overwrite && target.try_exists()? {
        return Ok(false);
    }
    crate::gui::replay_menu::copy_replay_file(&path(&inputs.last_replay_filename), &target)?;
    Ok(true)
}

fn snapshot_player_rows(roster: &[ScoreScreenPlayerSnapshot]) -> Vec<&ScoreScreenPlayerSnapshot> {
    (0..MAX_SLOTS)
        .filter_map(|index| {
            let slot = format!("player{index}");
            roster.iter().find(|player| player.player_name == slot)
        })
        .collect()
}

fn ranked_snapshot_players(roster: &[ScoreScreenPlayerSnapshot])
    -> (usize, std::collections::BTreeMap<i32, &ScoreScreenPlayerSnapshot>)
{
    let mut ranked = std::collections::BTreeMap::new();
    let mut player_count = 0;
    let mut adder = 1;
    for player in snapshot_player_rows(roster) {
        player_count += 1;
        let mut score = player.score_keeper.total_score();
        if ranked.contains_key(&score) {
            score += adder;
            adder += 1;
        }
        // C++ inserts into std::map after its one collision adjustment. If
        // that adjusted key is already present, insertion replaces its row.
        ranked.insert(score, player);
    }
    (player_count, ranked)
}

fn campaign_side_rows(
    roster: &[ScoreScreenPlayerSnapshot],
    score_local: &ScoreScreenPlayerSnapshot,
    is_single_player: bool,
) -> Vec<(String, ScoreGather, u32)> {
    let mut rows = Vec::new();
    for (side, is_friend) in [
        ("USA", true),
        ("China", true),
        ("GLA", true),
        ("USA", false),
        ("China", false),
        ("GLA", false),
    ] {
        let mut gather = ScoreGather::default();
        let mut included = false;
        let mut color = 0xffff_ffff;
        for player in roster {
            if player.id == score_local.id
                || player.base_side != side
                || (is_single_player && !player.list_in_score_screen)
                || !include_in_campaign_side_row(is_friend, player.relationship_to_local)
            {
                continue;
            }
            let score = &player.score_keeper;
            gather.total_buildings_built += score.get_total_buildings_built();
            gather.total_buildings_destroyed += score.get_total_buildings_destroyed();
            gather.total_buildings_lost += score.get_total_buildings_lost();
            gather.total_money_earned += score.get_total_money_earned();
            gather.total_money_spent += score.get_total_money_spent();
            gather.total_units_built += score.get_total_units_built();
            gather.total_units_destroyed += score.get_total_units_destroyed();
            gather.total_units_lost += score.get_total_units_lost();
            gather.side_icon = player.side_icon.clone();
            color = player.color_argb;
            included = true;
        }
        if included {
            let label = format!("GUI:{side}{}", if is_friend { "Allies" } else { "Enemies" });
            rows.push((label, gather, color));
        }
    }
    rows
}

/// C++ ScoreScreen.cpp:2163-2164 — ALLIES vs ENEMIES only. Neutral omitted.
fn include_in_campaign_side_row(
    is_friend: bool,
    relationship: Relationship,
) -> bool {
    match relationship {
        Relationship::Allies => is_friend,
        Relationship::Enemies => !is_friend,
        Relationship::Neutral => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(id: i32, earned: i32) -> ScoreScreenPlayerSnapshot {
        let mut score_keeper = game_engine::common::rts::score_keeper::ScoreKeeper::new();
        score_keeper.add_money_earned(earned);
        score_keeper.add_money_spent(earned / 2);
        ScoreScreenPlayerSnapshot {
            id,
            player_name: format!("player{id}"),
            display_name: format!("Commander {id}"),
            side: "USA".into(),
            base_side: "USA".into(),
            color_argb: 0xff112233,
            side_icon: "USA".into(),
            score_screen_image: String::new(),
            is_local: id == 0,
            is_observer: false,
            is_human: id == 0,
            is_neutral: false,
            is_active: true,
            has_objects: true,
            list_in_score_screen: true,
            relationship_to_local: Relationship::Enemies,
            rank_points: 0,
            score_keeper,
        }
    }

    #[test]
    fn scores_use_outgoing_roster_and_campaign_aggregation_without_a_layout() {
        let mut snapshot = ScoreScreenAcademySnapshot {
            end_frame: 120,
            show_advice: false,
            advice: Default::default(),
            player_roster: Some(vec![player(0, 300), player(1, 700), player(2, 100)]),
            is_single_player: Some(false),
            is_skirmish: Some(true),
            session_difficulty: None,
            skirmish_outcome: None,
            replay_multiplayer: None,
            map_name: String::new(),
            recorded_replay: None,
        };
        let ranked = rows(&snapshot);
        assert_eq!(ranked.len(), 3);
        assert_eq!(ranked[0].label, "Commander 1");
        assert_eq!(&ranked[1].counters.unwrap()[6..], &[300, 150]);
        snapshot.is_single_player = Some(true);
        snapshot.is_skirmish = Some(false);
        let campaign = rows(&snapshot);
        assert_eq!(campaign.len(), 2);
        assert_eq!(campaign[0].label, "GUI:Player");
        assert_eq!(campaign[1].label, "GUI:USAEnemies");
        assert_eq!(&campaign[1].counters.unwrap()[6..], &[800, 400]);
        snapshot.replay_multiplayer = Some(true);
        snapshot.player_roster.as_mut().unwrap()[2].is_observer = true;
        let replay = rows(&snapshot);
        assert_eq!(replay.len(), 3);
        assert!(replay[2].counters.is_none());
    }

    fn finished_match(roster: Vec<ScoreScreenPlayerSnapshot>, campaign: bool) -> ScoreScreenAcademySnapshot {
        ScoreScreenAcademySnapshot {
            end_frame: 100,
            show_advice: false,
            advice: Default::default(),
            player_roster: Some(roster),
            is_single_player: Some(campaign),
            is_skirmish: Some(!campaign),
            session_difficulty: Some(1),
            skirmish_outcome: None,
            replay_multiplayer: None,
            map_name: String::new(),
            recorded_replay: None,
        }
    }

    fn labels(snapshot: &ScoreScreenAcademySnapshot) -> Vec<String> {
        rows(snapshot).into_iter().map(|row| row.label).collect()
    }

    /// C++ moves a duplicate score up by one and then inserts it into a map
    /// keyed by score, so it can replace the row that already had that score.
    #[test]
    fn an_adjusted_duplicate_score_replaces_the_row_it_collides_with() {
        let roster = vec![player(0, 102), player(1, 101), player(2, 101)];
        assert_eq!(
            labels(&finished_match(roster, false)),
            ["Commander 2", "Commander 1"]
        );
    }

    #[test]
    fn campaign_rows_list_every_friendly_faction_before_the_enemies() {
        let mut roster = vec![player(0, 1)];
        for (id, side, relationship) in [
            (1, "GLA", Relationship::Enemies),
            (2, "China", Relationship::Enemies),
            (3, "USA", Relationship::Enemies),
            (4, "GLA", Relationship::Allies),
            (5, "China", Relationship::Allies),
            (6, "USA", Relationship::Allies),
        ] {
            let mut member = player(id, id * 10);
            member.base_side = side.into();
            member.relationship_to_local = relationship;
            roster.push(member);
        }
        assert_eq!(
            labels(&finished_match(roster, true)),
            [
                "GUI:Player",
                "GUI:USAAllies",
                "GUI:ChinaAllies",
                "GUI:GLAAllies",
                "GUI:USAEnemies",
                "GUI:ChinaEnemies",
                "GUI:GLAEnemies",
            ]
        );
    }

    /// An observer has no score, so the first human stands in and is left out
    /// of the faction totals.
    #[test]
    fn an_observed_campaign_scores_the_first_human() {
        let mut roster = vec![player(0, 1), player(1, 5), player(2, 15)];
        roster[0].is_observer = true;
        roster[0].is_human = false;
        roster[0].base_side = "Neutral".into();
        for ally in &mut roster[1..] {
            ally.is_human = true;
            ally.relationship_to_local = Relationship::Allies;
        }
        let table = rows(&finished_match(roster, true));
        assert_eq!(table.len(), 2);
        assert_eq!(table[0].counters.unwrap()[6], 5);
        assert_eq!(table[1].label, "GUI:USAAllies");
        assert_eq!(table[1].counters.unwrap()[6], 15);
    }

    #[test]
    fn named_replay_requires_confirmation_and_preserves_the_last_recording() {
        use crate::gui::replay_menu::ReplayMenuInputs;
        let dir = tempfile::tempdir().unwrap();
        let inputs = ReplayMenuInputs {
            replay_directory: dir.path().to_owned(),
            replay_extension: ".rep".into(),
            last_replay_filename: "00000000".into(),
            current_version: String::new(),
            current_version_number: 0,
            current_exe_crc: 0,
            current_ini_crc: 0,
            limits: game_engine::common::recorder::ReplayMenuMetadataLimits {
                color_count: 0,
                player_template_count: 0,
            },
            map_cache: std::sync::Arc::new(std::sync::Mutex::new(
                crate::map_util::MapCache::new_owned(),
            )),
        };
        let source = dir.path().join("00000000.rep");
        let target = dir.path().join("My game.rep");
        std::fs::write(&source, b"recording").unwrap();
        std::fs::write(&target, b"prior").unwrap();
        for invalid in ["", " ", "00000000", "other/path", "..\\escape"] {
            assert!(save_replay(&inputs, invalid, true).is_err());
        }
        assert!(!save_replay(&inputs, "My game", false).unwrap());
        assert_eq!(std::fs::read(&target).unwrap(), b"prior");
        assert!(save_replay(&inputs, "My game", true).unwrap());
        assert_eq!(std::fs::read(&target).unwrap(), b"recording");
        assert_eq!(std::fs::read(&source).unwrap(), b"recording");
    }

    #[test]
    fn campaign_side_row_skips_neutral_like_cpp() {
        for (friend, relationship, included) in [
            (true, Relationship::Allies, true),
            (true, Relationship::Enemies, false),
            (true, Relationship::Neutral, false),
            (false, Relationship::Enemies, true),
            (false, Relationship::Allies, false),
            (false, Relationship::Neutral, false),
        ] {
            assert_eq!(include_in_campaign_side_row(friend, relationship), included);
        }
    }
}
