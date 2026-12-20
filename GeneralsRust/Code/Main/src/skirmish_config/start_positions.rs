//! Skirmish start-position assignment and occupied non-observer team counting.

use super::*;

/// C++ `populateRandomStartPosition` (GameLogic.cpp:785-1048).
/// Unassigned (`-1`) slots get unused map start spots; first pick is random,
/// Assign random start spots to unpinned slots.
///
/// Matches C++ `populateRandomStartPosition` (`GameLogic.cpp:785-975`):
/// - Derives `num_players` from map metadata when supplied (`md->m_numPlayers`),
///   falling back to `starts.len()` or `MAX_SLOTS`.
/// - Treats any non-negative `start_position` (`posIdx >= 0 || posIdx >= numPlayers`
///   at `GameLogic.cpp:844`) as setting `has_start_spot_been_picked = true`, so a
///   stale out-of-range pin enters the farthest-spot branch with no random draw.
pub fn populate_random_start_position(
    slots: &mut [SkirmishSlotConfig],
    map_name: &str,
    random: &game_engine::common::random_value::SessionRandom,
) {
    let metadata_num_players = crate::game_logic::host_gamedata_lobby_residual::map_select_by_key(
        map_name,
    )
    .map(|(_, _, n, _)| i32::from(n));
    populate_random_start_position_with_player_count(
        slots,
        map_name,
        metadata_num_players,
        random,
    );
}

/// Same as [`populate_random_start_position`] with an explicit `MapMetaData.num_players`.
pub fn populate_random_start_position_with_player_count(
    slots: &mut [SkirmishSlotConfig],
    map_name: &str,
    metadata_num_players: Option<i32>,
    random: &game_engine::common::random_value::SessionRandom,
) {
    let starts = crate::game_logic::script_loader::parse_player_start_waypoints(map_name)
        .unwrap_or_default();
    let num_players = metadata_num_players
        .filter(|&n| n > 0)
        .unwrap_or_else(|| {
            if starts.is_empty() {
                MAX_SLOTS as i32
            } else {
                starts.len() as i32
            }
        });
    if num_players <= 0 {
        return;
    }

    let waypoint_pos = |idx: i32| -> Option<(f32, f32)> {
        starts
            .iter()
            .find(|(i, _, _)| *i == idx as u32)
            .map(|(_, wp, _)| (wp.x, wp.y))
    };
    let dist = |a: i32, b: i32| -> f32 {
        match (waypoint_pos(a), waypoint_pos(b)) {
            (Some(p1), Some(p2)) => {
                let dx = p1.0 - p2.0;
                let dy = p1.1 - p2.1;
                (dx * dx + dy * dy).sqrt()
            }
            _ => 1_000_000.0,
        }
    };

    let mut taken = vec![false; num_players as usize];
    for slot in slots.iter() {
        if !slot.is_active
            || matches!(
                slot.player_template,
                SkirmishPlayerTemplateSelection::Observer
            )
        {
            continue;
        }
        let pos = slot.start_position;
        if pos >= 0 && pos < num_players {
            taken[pos as usize] = true;
        }
    }

    let is_taken = |idx: i32, taken: &[bool], slots: &[SkirmishSlotConfig]| -> bool {
        if idx < 0 || idx >= num_players {
            return true;
        }
        taken[idx as usize]
            || slots.iter().any(|s| {
                s.is_active
                    && !matches!(s.player_template, SkirmishPlayerTemplateSelection::Observer)
                    && s.start_position == idx
            })
    };

    let mut team_pos = [-1i32; MAX_SLOTS];
    // C++ GameLogic.cpp:844-847: `if (posIdx >= 0 || posIdx >= numPlayers)` sets
    // `hasStartSpotBeenPicked = TRUE`, even for an out-of-range stale pin.
    let mut has_start_spot_been_picked = slots.iter().any(|s| {
        s.is_active
            && !matches!(s.player_template, SkirmishPlayerTemplateSelection::Observer)
            && s.start_position >= 0
    });

    for i in 0..slots.len() {
        if !slots[i].is_active
            || matches!(
                slots[i].player_template,
                SkirmishPlayerTemplateSelection::Observer
            )
        {
            continue;
        }
        let pos = slots[i].start_position;
        if pos >= 0 && pos < num_players {
            // C++ GameLogic.cpp:933-935 continues past already-pinned slots
            // without recording their team position: teamPosIdx is only set
            // when this loop assigns a spot, so a pinned teammate does not
            // pull later unpinned teammates into the closest-spot branch.
            continue;
        }

        let team = slots[i].team;
        let assigned = if !has_start_spot_been_picked {
            let mut pick = -1;
            for _ in 0..(num_players * 4).max(8) {
                let candidate = random.next_int(0, num_players - 1);
                if !is_taken(candidate, &taken, slots) {
                    pick = candidate;
                    break;
                }
            }
            if pick < 0 {
                pick = (0..num_players)
                    .find(|&n| !is_taken(n, &taken, slots))
                    .unwrap_or(0);
            }
            has_start_spot_been_picked = true;
            if team >= 0 && (team as usize) < MAX_SLOTS {
                team_pos[team as usize] = pick;
            }
            pick
        } else if team < 0 || (team as usize) >= MAX_SLOTS || team_pos[team as usize] < 0 {
            let mut farthest_index = -1;
            let mut farthest_distance = -1.0f32;
            for pos_idx in 0..num_players {
                if is_taken(pos_idx, &taken, slots) {
                    continue;
                }
                let mut sum = 0.0;
                for n in 0..num_players {
                    if taken[n as usize] && n != pos_idx {
                        sum += dist(pos_idx, n);
                    }
                }
                if farthest_index < 0 || sum > farthest_distance {
                    farthest_distance = sum;
                    farthest_index = pos_idx;
                }
            }
            let pick = if farthest_index >= 0 {
                farthest_index
            } else {
                0
            };
            if team >= 0 && (team as usize) < MAX_SLOTS {
                team_pos[team as usize] = pick;
            }
            pick
        } else {
            let team_home = team_pos[team as usize];
            let mut closest_idx = 0;
            let mut closest_dist = f32::MAX;
            for n in 0..num_players {
                if is_taken(n, &taken, slots) {
                    continue;
                }
                let d = dist(team_home, n);
                if d < closest_dist {
                    closest_dist = d;
                    closest_idx = n;
                }
            }
            closest_idx
        };

        if assigned >= 0 && assigned < num_players {
            taken[assigned as usize] = true;
        }
        slots[i].start_position = assigned;
    }

    // C++ GameLogic.cpp:1017-1047 — assign each occupied observer a random
    // taken start position (or 0 when no non-observer players are in the game),
    // drawing GameLogicRandomValue(0, num_players - 1) in slot_index order.
    let num_players_in_game = slots
        .iter()
        .filter(|s| {
            s.is_active
                && !matches!(s.player_template, SkirmishPlayerTemplateSelection::Observer)
        })
        .count();
    let has_any_taken = (0..num_players).any(|idx| is_taken(idx, &taken, slots));
    let mut observer_indices: Vec<usize> = slots
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            s.is_active && matches!(s.player_template, SkirmishPlayerTemplateSelection::Observer)
        })
        .map(|(i, _)| i)
        .collect();
    observer_indices.sort_by_key(|&i| slots[i].slot_index);
    for i in observer_indices {
        let mut pos_idx = if num_players_in_game == 0 || !has_any_taken {
            0
        } else {
            -1
        };
        while pos_idx == -1 {
            let candidate = random.next_int(0, num_players - 1);
            if is_taken(candidate, &taken, slots) {
                pos_idx = candidate;
            }
        }
        slots[i].start_position = pos_idx;
    }
}

pub(super) fn skirmish_num_teams(slots: &[SkirmishSlotConfig]) -> i32 {
    // C++ GameLogic.cpp:1482-1497 — count occupied non-observer teams.
    let mut num_teams = 0;
    let mut last_team = -2;
    for slot in slots {
        if !slot.is_active
            || matches!(
                slot.player_template,
                SkirmishPlayerTemplateSelection::Observer
            )
        {
            continue;
        }
        if slot.team == -1 || slot.team != last_team {
            num_teams += 1;
            last_team = slot.team;
        }
    }
    num_teams
}
