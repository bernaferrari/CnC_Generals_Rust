//! Line-oriented Balance Lab worker. One world at a time on a large-stack
//! thread, sharing only the harness definition cache across matches.
use generals_main::ai::AIDifficulty;
use generals_main::game_logic::VictoryCondition;
use generals_main::parallel_harness::{HeadlessSkirmish, SharedSkirmishAssets};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};

#[derive(Deserialize)]
struct Request {
    templates: [String; 2],
    map: String,
    difficulty: AIDifficulty,
    seed: u32,
    frames: u32,
}

fn emit(value: Value) -> io::Result<()> {
    // Separate protocol records from any engine diagnostics on stdout.
    let mut output = io::stdout().lock();
    writeln!(output, "LAB {value}")?;
    output.flush()
}

fn stats(game: &HeadlessSkirmish, id: u32) -> Result<Value, String> {
    let player = game
        .logic()
        .get_player(id)
        .ok_or_else(|| format!("lost player {id}"))?;
    let s = &player.statistics;
    Ok(json!({
        "actions": game.ai_actions(id),
        "elimination": game.logic().player_elimination(id),
        "cash": player.resources.supplies,
        "units": s.units_built(),
        "structures": s.structures_built(),
        "kills": s.units_destroyed(),
        "razed": s.structures_destroyed(),
        "collected": s.resources_collected,
        "spent": s.resources_spent(),
    }))
}

fn play(assets: &SharedSkirmishAssets, request: Request) -> Result<Value, String> {
    let map = &request.map;
    let path = format!("Maps/{map}/{map}.map");
    let game = assets.start_ai_match(
        &path,
        request.seed,
        request.templates.each_ref().map(String::as_str),
        request.difficulty,
    )?;
    drive(game, request.frames)
}

fn drive(mut game: HeadlessSkirmish, limit: u32) -> Result<Value, String> {
    let start = game.frame();
    for elapsed in 1..=limit {
        game.advance();
        if game.frame() != start.wrapping_add(elapsed) {
            return Err(format!(
                "simulation stopped advancing at frame {}",
                game.frame()
            ));
        }
        let outcome = game.outcome();
        if outcome.is_none() && elapsed != limit && elapsed % 300 != 0 && elapsed != 1 {
            continue;
        }
        let result = match outcome {
            Some(VictoryCondition::Winner(0)) => "left",
            Some(VictoryCondition::Winner(1)) => "right",
            Some(VictoryCondition::Winner(id)) => return Err(format!("unexpected winner {id}")),
            Some(VictoryCondition::Draw) => "draw",
            None if elapsed == limit => "timeout",
            None => "running",
        };
        let record = json!({
            "result": result, "frame": elapsed,
            "stats": [stats(&game, 0)?, stats(&game, 1)?],
        });
        if result != "running" {
            return Ok(record);
        }
        emit(record).map_err(|e| e.to_string())?;
    }
    Err("expected a positive frame limit".into())
}

fn run() -> Result<(), String> {
    let assets = SharedSkirmishAssets::load_retail().map_err(|e| e.to_string())?;
    for line in io::stdin().lock().lines() {
        let request =
            serde_json::from_str(&line.map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        let value =
            play(&assets, request).unwrap_or_else(|error| json!({"result":"error","error":error}));
        emit(value).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn main() -> Result<(), String> {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(run)
        .map_err(|e| e.to_string())?
        .join()
        .map_err(|_| "simulation panicked".to_owned())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires installed retail assets"]
    fn retail_ai_ticks_and_elimination() {
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                let assets = SharedSkirmishAssets::load_retail().unwrap();
                for (defeated, result) in [
                    (vec![], "timeout"),
                    (vec![1], "left"),
                    (vec![0], "right"),
                    (vec![0, 1], "draw"),
                ] {
                    let mut game = assets
                        .start_ai_match(
                            "Maps/Tournament Desert/Tournament Desert.map",
                            1234,
                            ["FactionAmericaAirForceGeneral", "FactionChinaTankGeneral"],
                            AIDifficulty::Medium,
                        )
                        .unwrap();
                    // Separate test worlds only. A real tick must observe the
                    // elimination, including simultaneous removal for a draw.
                    let ids: Vec<_> = game
                        .logic()
                        .host_objects()
                        .registered_values()
                        .filter(|o| o.owner_player_id.is_some_and(|id| defeated.contains(&id)))
                        .map(|o| o.id)
                        .collect();
                    for id in ids {
                        game.logic_mut().destroy_object(id).unwrap();
                    }
                    let record = drive(game, 180).unwrap();
                    assert_eq!(record["result"], result);
                    for id in [0, 1] {
                        let event = &record["stats"][id as usize]["elimination"];
                        assert_eq!(event.is_object(), defeated.contains(&id));
                        if defeated.contains(&id) {
                            assert_eq!(event["player_id"], id);
                            assert_eq!(event["victory_buildings"], 0);
                        }
                    }
                    if defeated.is_empty() {
                        assert_eq!(record["frame"], 180);
                        for stats in record["stats"].as_array().unwrap() {
                            assert!(stats["actions"].as_u64().unwrap() > 0);
                        }
                    } else {
                        assert!(record["frame"].as_u64().unwrap() < 180);
                    }
                }
            })
            .unwrap()
            .join()
            .unwrap();
    }
}
