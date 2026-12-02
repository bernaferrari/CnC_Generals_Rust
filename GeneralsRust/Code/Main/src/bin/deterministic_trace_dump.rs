use anyhow::{Context, Result, bail};
use generals_main::command_system::{CommandType, GameCommand, ModifierKeys};
use generals_main::deterministic_trace::{FrameTrace, TraceScenario, run_trace_scenario};
use generals_main::game_logic::{GameLogic, ObjectId, Player, Team};
use glam::Vec3;
use serde::Serialize;
use std::env;
use std::io::{self, BufWriter, Write};
use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};

const RETAIL_SCENARIO: &str = "lone_eagle.v1";
const DEFAULT_FINAL_FRAME: u32 = 6;
const SMOKE_SEED: [u32; 6] = [
    0x12345678, 0x9abcdef0, 0x13579bdf, 0x2468ace0, 0xfedcba98, 0x76543210,
];

#[derive(Debug)]
struct Args {
    scenario: String,
    final_frame: u32,
    output: Option<PathBuf>,
}

#[derive(Debug, Serialize)]
struct TraceDump {
    schema: &'static str,
    scenario: String,
    final_frame: u32,
    frames: Vec<FrameTrace>,
}

fn main() -> Result<()> {
    let args = Args::parse(env::args().skip(1))?;
    if args.final_frame == 0 {
        bail!("a frame trace needs at least one frame");
    }
    match args.output.as_deref() {
        #[cfg(not(target_arch = "wasm32"))]
        Some(path) => {
            let parent = path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(std::path::Path::new("."));
            let mut file = tempfile::NamedTempFile::new_in(parent)
                .with_context(|| format!("creating trace in {}", parent.display()))?;
            write_trace(&args, file.as_file_mut())?;
            file.persist(path)
                .with_context(|| format!("writing {}", path.display()))?;
        }
        #[cfg(target_arch = "wasm32")]
        Some(path) => write_trace(&args, std::fs::File::create(path)?)?,
        None => write_trace(&args, io::stdout().lock())?,
    }
    Ok(())
}

fn write_trace(args: &Args, output: impl Write) -> Result<()> {
    let mut output = BufWriter::new(output);
    if args.scenario == RETAIL_SCENARIO {
        write_lone_eagle(&mut output, args.final_frame)?;
    } else {
        let dump = run_named_scenario(&args.scenario, args.final_frame)?;
        serde_json::to_writer_pretty(&mut output, &dump)?;
    }
    writeln!(output)?;
    output.flush()?;
    Ok(())
}

// A thousand retail frames can contain millions of object records. Keep only
// the current capture live and emit the same envelope as the smoke producer.
fn write_lone_eagle(output: &mut impl Write, final_frame: u32) -> Result<()> {
    use generals_main::parallel_harness::{HeadlessSkirmish, SharedSkirmishAssets};

    let assets = SharedSkirmishAssets::load_retail().map_err(anyhow::Error::msg)?;
    let mut game = HeadlessSkirmish::start(&assets, 0).map_err(anyhow::Error::msg)?;
    write!(
        output,
        r#"{{"schema":"generals.frame_trace.v2","scenario":"{RETAIL_SCENARIO}","producer":"generalsrust-headless-skirmish","final_frame":{final_frame},"frames":["#
    )?;
    // start() has already advanced through the first logic update.
    for frame in 1..=final_frame {
        if frame > 1 {
            game.advance();
            write!(output, ",")?;
        }
        if game.frame() != frame {
            bail!(
                "expected Lone Eagle frame {frame}, simulation reached {}",
                game.frame()
            );
        }
        let logic = game.logic();
        let capture =
            logic.with_own_services(|| FrameTrace::from_game_logic(logic, Vec::new(), None));
        serde_json::to_writer(&mut *output, &capture)?;
    }
    write!(output, "]}}")?;
    Ok(())
}

fn run_named_scenario(scenario: &str, final_frame: u32) -> Result<TraceDump> {
    match scenario {
        "smoke_attack" => {
            let (mut game_logic, attacker, target) = smoke_attack_game_logic()?;
            let scenario = TraceScenario::new(SMOKE_SEED, final_frame).with_commands(
                1,
                vec![command(
                    1,
                    CommandType::AttackObject { target_id: target },
                    vec![attacker],
                )],
            );
            let frames = run_trace_scenario(&mut game_logic, &scenario)?;
            Ok(TraceDump {
                schema: "generals.frame_trace.v2",
                scenario: "smoke_attack".to_string(),
                final_frame,
                frames,
            })
        }
        other => {
            bail!("unknown scenario '{other}', expected 'smoke_attack' or '{RETAIL_SCENARIO}'")
        }
    }
}

impl Args {
    fn parse<I>(args: I) -> Result<Self>
    where
        I: IntoIterator<Item = String>,
    {
        let mut scenario = "smoke_attack".to_string();
        let mut final_frame = DEFAULT_FINAL_FRAME;
        let mut output = None;
        let mut iter = args.into_iter();

        while let Some(arg) = iter.next() {
            match arg.as_str() {
                "--scenario" => {
                    scenario = iter.next().context("--scenario requires a scenario name")?;
                }
                "--frames" => {
                    let value = iter.next().context("--frames requires a frame count")?;
                    final_frame = value
                        .parse()
                        .with_context(|| format!("invalid --frames value '{value}'"))?;
                }
                "--output" => {
                    output = Some(PathBuf::from(
                        iter.next().context("--output requires a file path")?,
                    ));
                }
                "--help" | "-h" => {
                    println!(
                        "Usage: deterministic_trace_dump [--scenario smoke_attack|lone_eagle.v1] [--frames N] [--output path]"
                    );
                    std::process::exit(0);
                }
                other => bail!("unknown argument '{other}'"),
            }
        }

        Ok(Self {
            scenario,
            final_frame,
            output,
        })
    }
}

fn smoke_attack_game_logic() -> Result<(GameLogic, ObjectId, ObjectId)> {
    let mut game_logic = GameLogic::new();
    game_logic
        .admit_object_ini_sources([(
            "TraceObjects.ini".into(),
            r#"
Object TraceHumvee
    KindOf = VEHICLE SELECTABLE CAN_ATTACK
    Body = ActiveBody Body
        MaxHealth = 360
        InitialHealth = 360
    End
    Behavior = AIUpdateInterface Brain
    End
    WeaponSet
        Conditions = NONE
        Weapon = PRIMARY TraceGun
    End
End
Object TraceTechnical
    KindOf = VEHICLE SELECTABLE
    Body = ActiveBody Body
        MaxHealth = 240
        InitialHealth = 240
    End
End
"#
            .into(),
        )])
        .map_err(anyhow::Error::msg)?;
    let mut weapon = generals_sim::weapon::WeaponDefinition::new("TraceGun".into());
    weapon.primary_damage = 25.0;
    weapon.attack_range = 100.0;
    weapon.projectile_name = "NONE".into();
    game_logic
        .admit_receiving_weapon_snapshot(vec![("TraceGun".into(), weapon)])
        .map_err(anyhow::Error::msg)?;

    let mut source_player = Player::new(0, Team::USA, "USA", true);
    let mut target_player = Player::new(1, Team::GLA, "GLA", false);
    // Distinct factions alone do not declare enemies for owner-admitted units.
    source_player.alliance_team = 0;
    target_player.alliance_team = 1;
    game_logic.add_player(source_player);
    game_logic.add_player(target_player);
    let humvee = game_logic
        .create_object("TraceHumvee", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .context("creating trace attacker")?;
    let technical = game_logic
        // Keep the fixture inside the retail close-range LOS bypass. The
        // differential trace is meant to exercise command/combat state, not
        // depend on whichever terrain/path grid another test initialized.
        .create_object("TraceTechnical", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .context("creating trace target")?;

    Ok((game_logic, humvee, technical))
}

fn command(
    command_id: u32,
    command_type: CommandType,
    selected_units: Vec<ObjectId>,
) -> GameCommand {
    GameCommand {
        command_type,
        player_id: 0,
        command_id,
        timestamp: UNIX_EPOCH + Duration::from_secs(command_id as u64),
        selected_units,
        modifier_keys: ModifierKeys::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke_attack_dump_is_stable_json() {
        let dump = run_named_scenario("smoke_attack", 3).expect("scenario should run");
        let json = serde_json::to_string(&dump).expect("dump should serialize");

        assert!(json.contains("\"schema\":\"generals.frame_trace.v2\""));
        assert_eq!(dump.frames.len(), 3);
        assert_eq!(dump.frames[0].commands[0].command_id, 1);
        let victim = dump.frames[2]
            .objects
            .iter()
            .find(|object| object.template == "TraceTechnical")
            .unwrap();
        assert!(victim.health < victim.max_health);
        assert_ne!(dump.frames[0].crc, dump.frames[2].crc);
    }

    #[test]
    fn unknown_scenario_is_rejected() {
        let err = run_named_scenario("missing", 1).expect_err("unknown scenario should fail");
        assert!(err.to_string().contains("unknown scenario"));
    }
}
