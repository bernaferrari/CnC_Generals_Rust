//! Single-player host. The native skirmish, TD rules and retail asset caches
//! live on one owning thread. HTTP requests carry orders or request snapshots.
#![recursion_limit = "512"]

// The existing bridge is a binary target. Compile its unmodified readers and
// world exporter here, without adding a mode to the parity workspace.
#[allow(dead_code)]
mod actions;
mod actors;
#[allow(dead_code)]
#[path = "../../GeneralsRust/Code/Tools/three_bridge/src/assets.rs"]
mod assets;
#[allow(dead_code)]
#[path = "../../GeneralsRust/Code/Tools/three_bridge/src/combat.rs"]
mod combat;
#[allow(dead_code)]
#[path = "../../GeneralsRust/Code/Tools/three_bridge/src/destruction.rs"]
mod destruction;
mod field;
mod operation;
#[cfg(test)]
mod patrol;
mod portraits;
mod rangers;
mod routes;
mod server;
#[allow(dead_code)]
#[path = "../../GeneralsRust/Code/Tools/three_bridge/src/session.rs"]
mod session;
#[cfg(test)]
#[allow(dead_code)]
#[path = "../../Switchback/examples/support/mod.rs"]
mod support;
#[allow(dead_code)]
#[path = "../../GeneralsRust/Code/Tools/three_bridge/src/wire.rs"]
mod wire;

use anyhow::{Context, Result, anyhow, ensure};
use assets::BridgeAssets;
use generals_main::parallel_harness::SharedSkirmishAssets;
use operation::Operation;

fn main() -> Result<()> {
    let verify = std::env::args().any(|a| a == "--verify");
    let port = std::env::var("DEFENSE_PORT")
        .unwrap_or_else(|_| "4191".into())
        .parse::<u16>()?;
    let (tx, rx) = tokio::sync::mpsc::channel::<server::Request>(96);
    let (loaded, ready) = std::sync::mpsc::sync_channel(1);
    let worker = std::thread::Builder::new()
        .name("generals-defense".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || -> Result<()> {
            let shared = SharedSkirmishAssets::load_retail().map_err(|e| anyhow!("{e}"))?;
            let mut assets = BridgeAssets::mount(shared.install_root())?;
            println!(
                "Mounted {} archives, {} models, {} maps.",
                assets.loaded_archives().len(),
                assets.list_models().len(),
                assets.list_maps().len()
            );
            for key in operation::TOWER_MODELS.iter()
                .chain(operation::UNIT_MODELS.iter())
                .chain(["ABBtCmdHQ","CBSandBW1","AIRngr_SKN"].iter()) {
                ensure!(assets.load_model(key).is_some_and(|model| !model.meshes.is_empty()),
                  "Missing retail model {key}. Set GENERALS_RETAIL_CONTENT_ROOT to the Zero Hour installation next to the base Generals game. See GeneralsDefense/README.md.");
            }
            if verify {
                return verify_retail(&shared, &mut assets);
            }
            let mut host = server::Host::new(shared, assets);
            loaded.send(())?;
            host.serve(rx);
            Ok(())
        })?;
    if verify || ready.recv().is_err() {
        return worker
            .join()
            .map_err(|_| anyhow!("skirmish worker panicked"))?;
    }
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(server::listen(port, tx))
}

fn verify_retail(shared: &SharedSkirmishAssets, assets: &mut BridgeAssets) -> Result<()> {
    use switchback::{Battle, Phase, campaign::Spawn};
    for (i, key) in operation::TOWER_MODELS
        .iter()
        .chain(operation::UNIT_MODELS.iter())
        .enumerate()
    {
        portraits::image(assets, i).with_context(|| format!("Portrait for {key}"))?;
    }
    for id in [1, 6, 12, 18, 24, 30] {
        let mut op = Operation::new(shared, assets, 1, id, 0, "")?;
        // Admit every enemy class together, then verify actual host motion.
        let mut map = op.battle.map().clone();
        map.waves[0].spawns = (0..actors::ENEMIES.len())
            .map(|kind| Spawn {
                kind,
                lane: 0,
                tick: 0,
            })
            .collect();
        op.battle = Battle::new(map, 0);
        let tower = id / 6;
        let pad = op
            .battle
            .map()
            .pads
            .iter()
            .enumerate()
            .max_by(|a, b| a.1[0].total_cmp(&b.1[0]))
            .unwrap()
            .0;
        ensure!(op.battle.act("build", pad, tower, [0.; 2]));
        op.sync()?;
        let start = op.sim.frame();
        ensure!(op.battle.act("start", 0, 0, [0.; 2]));
        op.advance(1)?;
        let initial = op.snapshot()?;
        op.advance(5)?;
        let frame = op.snapshot()?;
        let rows = frame["frame"]["objects"]
            .as_array()
            .context("missing objects")?;
        ensure!(op.sim.frame() == start + 6);
        ensure!(
            rows.iter()
                .any(|v| v["templateName"] == actors::TOWERS[tower]),
            "unrecognized tower on map {id}"
        );
        for name in actors::ENEMIES {
            let current = rows
                .iter()
                .find(|v| v["templateName"] == name)
                .with_context(|| format!("missing {name}"))?;
            let prev = initial["frame"]["objects"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["id"] == current["id"])
                .context("missing previous position")?;
            ensure!(prev["position"] != current["position"], "stationary {name}");
        }
        println!(
            "{} | frame {} | {} | origin {:?} | {} actors including {}",
            op.world.map_name,
            op.sim.frame(),
            op.battle.map().name,
            op.origin,
            rows.len(),
            actors::TOWERS[tower]
        );
    }
    let mut op = Operation::new(shared, assets, 2, 0, 0, "")?;
    ensure!(op.battle.act("build", 2, 0, [0.; 2]) && op.battle.act("build", 3, 3, [0.; 2]));
    op.sync()?;
    let start = std::time::Instant::now();
    ensure!(op.battle.act("start", 0, 0, [0.; 2]));
    op.advance(field::APPROACH + 24)?;
    ensure!(op.order("swap", 2, 3, [0.; 2]));
    op.sync()?;
    ensure!(op.order("strike", 0, 0, [3., 5.]));
    op.sync()?;
    op.advance(1500)?;
    let result = op.snapshot()?;
    let p = &op.battle.state().plan;
    ensure!(
        p.phase == Phase::Plan
            && p.wave == 1
            && p.kills + p.leaks as usize == op.battle.map().waves[0].spawns.len()
            && p.life > 0,
        "incomplete first wave"
    );
    ensure!(
        !result["frame"]["objects"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["tdRole"] == "unit")
    );
    println!(
        "Copper Bend wave 1 | {} ticks in {:.2}s | {} kills | {} integrity | swap + strike",
        p.ticks,
        start.elapsed().as_secs_f32(),
        p.kills,
        p.life
    );
    let save = op.checkpoint();
    let restored = Operation::new(shared, assets, 3, 0, 0, &save)?;
    ensure!(restored.checkpoint() == save, "mission checkpoint changed");
    Ok(())
}
