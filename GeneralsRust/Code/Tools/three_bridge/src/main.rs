//! `generals-three-bridge`: local HTTP + WebSocket bridge serving live
//! `GeneralsRust` `PresentationFrame` snapshots, terrain/water/lighting world
//! data, decoded W3D models, and PNG textures to the `GeneralsThree` Three.js
//! renderer.

mod actions;
mod assets;
mod combat;
mod destruction;
mod pack;
mod server;
mod session;
mod wire;

use crate::assets::BridgeAssets;
use crate::session::{BridgeConfig, SharedBridgeState, SimSession, load_shared_retail_assets, run_sim_thread};
use anyhow::{Context, Result};
use clap::Parser;
use env_logger::Env;
use log::info;
use parking_lot::{Mutex, RwLock};
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::{broadcast, mpsc};

#[derive(Parser, Debug)]
#[command(name = "generals-three-bridge", about = "HTTP/WS bridge for the GeneralsThree Three.js renderer")]
struct Args {
    #[arg(long, default_value_t = 4177)]
    port: u16,
    #[arg(long, default_value = "127.0.0.1")]
    host: String,
    #[arg(long)]
    retail_root: Option<String>,
    #[arg(long)]
    map: Option<String>,
    #[arg(long, default_value_t = 1234)]
    seed: u32,
    #[arg(long, default_value_t = false)]
    paused: bool,
    /// Queue the opening demo orders. Use --demo-orders=false for a clean match.
    #[arg(long, action = clap::ArgAction::Set, num_args = 0..=1, default_value_t = true, default_missing_value = "true")]
    demo_orders: bool,
    #[arg(long, default_value_t = 0)]
    local_player: u32,
    /// Export an offline self-contained scene pack (`generals.scene_pack.v1`) and exit.
    #[arg(long)]
    export_pack: Option<String>,
    /// Number of logic frames to record when using `--export-pack`.
    #[arg(long, default_value_t = 60)]
    export_frames: u32,
}

#[tokio::main]
async fn main() -> Result<()> {
    env_logger::Builder::from_env(Env::default().default_filter_or("info")).init();
    let args = Args::parse();

    let config = BridgeConfig {
        retail_root: args.retail_root.clone(),
        map_path: args.map.clone(),
        seed: args.seed,
        start_paused: args.paused,
        demo_orders: args.demo_orders,
        local_player_id: args.local_player,
    };

    if let Some(export_dir) = args.export_pack.clone() {
        let export_frames = args.export_frames;
        let manifest = std::thread::Builder::new()
            .name("bridge-export".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(move || {
                pack::export_scene_pack(std::path::Path::new(&export_dir), &config, export_frames)
            })?
            .join()
            .map_err(|_| anyhow::anyhow!("bridge export thread panicked"))??;
        println!(
            "EXPORT OK: map={} frames={} models={} textures={} bytes={}",
            manifest.map_name,
            manifest.frame_count,
            manifest.models.len(),
            manifest.textures.len(),
            manifest.total_bytes
        );
        return Ok(());
    }

    info!("Loading retail assets and starting headless skirmish...");
    let (session, wire_world, wire_frame, bridge_assets) = std::thread::Builder::new()
        .name("bridge-boot".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || -> Result<_> {
            let shared_assets = load_shared_retail_assets(config.retail_root.as_deref())?;
            let install_root = shared_assets.install_root().map(|p| p.to_path_buf());
            let mut bridge_assets = BridgeAssets::mount(install_root.as_deref())?;
            let (session, world, frame) = SimSession::start(shared_assets, &config, &mut bridge_assets)?;
            Ok((session, world, frame, bridge_assets))
        })?
        .join()
        .map_err(|_| anyhow::anyhow!("bridge boot thread panicked"))??;

    let status = session.status(&bridge_assets);
    info!(
        "Ready: map={} frame={} objects={} models={} textures={} archives={}",
        status.map_path,
        status.frame,
        status.object_count,
        status.model_count,
        status.texture_count,
        status.loaded_archives.len()
    );

    let (command_tx, command_rx) = mpsc::unbounded_channel();
    let (event_tx, _) = broadcast::channel(64);
    let state = Arc::new(SharedBridgeState {
        assets: Mutex::new(bridge_assets),
        view: RwLock::new(session::PublishedView {
            world: wire_world,
            frame: wire::PublishedFrame::new(wire_frame),
        }),
        status: RwLock::new(status),
        command_tx,
        event_tx,
    });

    let sim_state = Arc::clone(&state);
    std::thread::Builder::new()
        .name("bridge-sim".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || run_sim_thread(session, sim_state, command_rx))
        .context("spawn bridge simulation thread")?;

    let addr: SocketAddr = format!("{}:{}", args.host, args.port).parse()?;
    server::run_http_server(addr, state).await
}

#[cfg(test)]
mod tests {
    use crate::wire;
    use std::sync::Arc;
    use crate::assets::BridgeAssets;
    use crate::session::{BridgeConfig, SimSession, load_shared_retail_assets};

    #[test]
    fn clean_paused_match_is_opt_in() {
        use clap::Parser;
        for args in [vec!["bridge"], vec!["bridge", "--demo-orders"]] {
            assert!(super::Args::try_parse_from(args).unwrap().demo_orders);
        }
        let args = super::Args::try_parse_from(["bridge", "--paused", "--demo-orders=false"]).unwrap();
        assert!(args.paused && !args.demo_orders);
    }

    #[test]
    fn retail_bridge_smoke_test() {
        let handle = std::thread::Builder::new()
            .name("bridge-smoke".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                let shared = load_shared_retail_assets(None).expect("retail assets load");
                let install = shared.install_root().map(|p| p.to_path_buf());
                let mut assets = BridgeAssets::mount(install.as_deref()).expect("mount archives");
                assert!(!assets.list_models().is_empty(), "expected retail W3D models");
                assert!(!assets.list_maps().is_empty(), "expected retail maps");

                let config = BridgeConfig {
                    retail_root: None,
                    map_path: None,
                    seed: 42,
                    start_paused: true,
                    demo_orders: false,
                    local_player_id: 0,
                };
                let (mut session, world, frame) =
                    SimSession::start(shared, &config, &mut assets).expect("start skirmish");
                assert!(!world.props.is_empty(), "expected authored scenery on Lone Eagle");
                assert!(world.heightmap.is_some(), "expected Lone Eagle heightmap");
                let hm = world.heightmap.as_ref().unwrap();
                assert!(hm.width > 64 && hm.height > 64, "unexpected heightmap size {}x{}", hm.width, hm.height);
                assert!(!frame.objects.is_empty(), "expected live objects on Lone Eagle");
                let json = serde_json::to_value(frame.as_ref()).expect("serialize first frame");
                assert_eq!(json["damageFields"], serde_json::json!([]));
                assert!(json["objects"].as_array().unwrap().iter()
                    .all(|actor| actor.get("previewDefense").is_none()));

                let next = session.tick_and_snapshot(true, &mut assets).expect("advance tick");
                assert_eq!(next.frame, frame.frame + 1);

                let mut snapshot = wire::PublishedFrame::new(frame.clone());
                assert_eq!(serde_json::to_value(&snapshot).unwrap(), json);
                let mut delta = (*next).clone();
                delta.fow_grid = None;
                delta.fow_revision = frame.fow_revision;
                let shared = Arc::new(delta.clone());
                let stream = snapshot.publish(Arc::clone(&shared));
                let subscriber = stream.clone();
                // The producer, retained snapshot and both deliveries all
                // reference the same frame, including the full actor roster.
                assert_eq!(Arc::strong_count(&shared), 4);
                let msg = wire::ServerMessage::Frame { data: subscriber };
                let packet = serde_json::to_value(msg).unwrap();
                assert_eq!(packet["kind"], "frame");
                assert_eq!(packet["data"], serde_json::to_value(&delta).unwrap());
                crate::server::check_lag_recovery(world.clone(), frame.clone(), shared.clone());
                snapshot.publish(shared);
                let reconnect = snapshot.clone();
                assert_eq!(serde_json::to_value(&reconnect).unwrap()["fowGrid"], json["fowGrid"]);
                assert!(json["fowGrid"].is_object());
                delta.fow_revision += 1;
                snapshot.publish(Arc::new(delta.clone()));
                assert!(serde_json::to_value(&snapshot).unwrap().get("fowGrid").is_none());
                snapshot.publish(frame.clone());
                delta.fow_revision = frame.fow_revision;
                delta.world_revision += 1;
                snapshot.publish(Arc::new(delta));
                assert!(serde_json::to_value(&snapshot).unwrap().get("fowGrid").is_none());
                assert_eq!(serde_json::to_value(&reconnect).unwrap()["fowGrid"], json["fowGrid"]);

                let hq = assets.load_model("ABBtCmdHQ").expect("retail USA command center");
                let building: Vec<_> = hq.meshes.iter().filter(|m| m.name == "BUILDING").collect();
                assert!(building.len() > 1, "all wall and roof polygons received the slab texture");
                assert!(building.iter().any(|m| m.material.texture_name.as_deref() == Some("ATHQSlab.tga")));
                assert!(building.iter().any(|m| m.material.texture_name.as_deref() == Some("ATHQDoor02.tga")));

                // Resolve a real retail W3D model from the mounted archives.
                let model = assets.load_model("AVDozer")
                    .or_else(|| assets.load_model("AVCONSTDOZ"))
                    .or_else(|| {
                        frame.objects.iter()
                            .find(|o| !o.model_key.is_empty())
                            .and_then(|o| assets.load_model(&o.model_key))
                    })
                    .expect("expected at least one real W3D model to load");
                assert!(!model.meshes.is_empty(), "expected visible meshes in model {}", model.name);

                println!(
                    "SMOKE OK: archives={} models={} maps={} textures={} map={} hm={}x{} objs={} sample_model={}({} meshes)",
                    assets.loaded_archives().len(),
                    assets.list_models().len(),
                    assets.list_maps().len(),
                    assets.texture_count(),
                    world.map_path,
                    hm.width,
                    hm.height,
                    frame.objects.len(),
                    model.name,
                    model.meshes.len(),
                );

                // Decode a real texture to valid PNG (try model textures then terrain textures).
                let candidates: Vec<String> = model.meshes.iter()
                    .filter_map(|m| m.material.texture_name.clone())
                    .chain(world.texture_classes.iter().filter_map(|tc| tc.resolved_texture.clone()))
                    .collect();
                let (tex_name, png) = candidates.iter()
                    .find_map(|name| assets.load_texture_png(name).map(|p| (name.clone(), p)))
                    .unwrap_or_else(|| panic!("failed to decode any texture from candidates: {candidates:?}"));
                assert!(png.starts_with(&[137, 80, 78, 71, 13, 10, 26, 10]), "invalid PNG header for {tex_name}");
                println!("SMOKE TEXTURE OK: {tex_name} -> {} bytes PNG", png.len());
            })
            .expect("spawn smoke thread");
        handle.join().expect("smoke thread panicked");
    }

    #[test]
    fn export_pack_smoke_test() {
        let handle = std::thread::Builder::new()
            .name("bridge-export-smoke".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                let out = std::env::temp_dir().join(format!(
                    "generals-three-pack-smoke-{}",
                    std::process::id()
                ));
                let _ = std::fs::remove_dir_all(&out);
                let config = BridgeConfig {
                    retail_root: None,
                    map_path: Some("maps/tournament desert/tournament desert.map".into()),
                    seed: 42,
                    start_paused: true,
                    demo_orders: false,
                    local_player_id: 0,
                };
                let manifest = crate::pack::export_scene_pack(&out, &config, 4)
                    .expect("export scene pack");
                assert_eq!(manifest.schema, "generals.scene_pack.v1");
                assert_eq!(manifest.frame_count, 4);
                assert!(!manifest.models.is_empty(), "expected exported W3D models");
                assert!(!manifest.textures.is_empty(), "expected exported PNG textures");
                assert!(out.join("manifest.json").is_file());
                assert!(out.join("world.json").is_file());
                assert!(out.join("frames.json").is_file());
                // Two of these vehicles snap more than four world units from
                // their authored position. A duplicate prop survives a kill.
                let read_json = |name: &str| -> serde_json::Value {
                    serde_json::from_slice(&std::fs::read(out.join(name)).unwrap()).unwrap()
                };
                let world = read_json("world.json");
                let frames = read_json("frames.json");
                let props = world["props"].as_array().unwrap();
                let actors = frames[0]["objects"].as_array().unwrap();
                assert!(props.iter().any(|p| p["isTree"] == true));
                for name in ["CarTaxiCab02", "ForkliftSmall"] {
                    assert!(actors.iter().any(|o| o["templateName"] == name));
                    assert!(!props.iter().any(|p| p["templateName"] == name));
                }
                let (last, earlier) = frames.as_array().unwrap().split_last().unwrap();
                for frame in earlier {
                    assert!(frame["objects"].as_array().unwrap().iter()
                        .all(|actor| actor.get("previewDefense").is_none()));
                }
                let warehouse = last["objects"].as_array().unwrap().iter()
                    .find(|o| o["templateName"] == "IndustrialBuilding01").unwrap();
                let defense = &warehouse["previewDefense"];
                assert_eq!(defense["airborne"], false);
                for key in ["explosion", "flame", "radiation", "toxin"] {
                    assert!(defense[key].is_number(), "missing armor response for {key}");
                }
                assert!(defense["centerHeight"].as_f64().unwrap() > 0.0);
                assert!(defense["sphereRadius"].as_f64().unwrap() > 0.0);
                println!(
                    "EXPORT SMOKE OK: {} frames, {} models, {} textures, {} bytes",
                    manifest.frame_count,
                    manifest.models.len(),
                    manifest.textures.len(),
                    manifest.total_bytes
                );
                let _ = std::fs::remove_dir_all(&out);
            })
            .expect("spawn export smoke thread");
        handle.join().expect("export smoke thread panicked");
    }
}
