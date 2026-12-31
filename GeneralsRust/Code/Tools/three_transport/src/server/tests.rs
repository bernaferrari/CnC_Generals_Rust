//! Exercise the production HTTP handler and subscriber handoff in memory.
use super::*;
use crate::wire::{
    Action, CommandAim, WireFowGrid, WireFrame, WireHud, WireStatus, WireW3DModel, WireWorld,
};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{broadcast, mpsc};

struct Catalog {
    maps: [String; 1],
}

impl AssetSource for Catalog {
    fn list_maps(&self) -> &[String] {
        &self.maps
    }

    fn list_models(&self) -> &[String] {
        &[]
    }

    fn load_model(&mut self, _: &str) -> Option<Arc<WireW3DModel>> {
        None
    }

    fn load_texture_png(&mut self, _: &str) -> Option<Arc<Vec<u8>>> {
        None
    }
}

fn snapshot(name: &str) -> Arc<WireFrame> {
    Arc::new(WireFrame {
        world_revision: 1,
        frame: 30,
        fow_revision: 7,
        fow_grid: Some(Arc::new(WireFowGrid {
            active: true,
            texels_b64: name.into(),
            ..Default::default()
        })),
        hud: WireHud {
            actions: vec![Action {
                source_id: 42,
                name: name.into(),
                label: "Move".into(),
                kind: "order",
                target: CommandAim::Ground,
                enabled: true,
                status: "",
                progress: None,
                cost: None,
            }],
            ..Default::default()
        },
        ..Default::default()
    })
}

fn world(name: &str) -> Arc<WireWorld> {
    Arc::new(WireWorld {
        world_revision: 1,
        map_path: name.into(),
        ..Default::default()
    })
}

fn next_frame(name: &str) -> Arc<WireFrame> {
    let mut frame = snapshot(name);
    let next = Arc::make_mut(&mut frame);
    next.frame += 1;
    next.fow_grid = None;
    frame
}

fn host(
    name: &str,
) -> (
    Arc<SharedBridgeState<Catalog>>,
    mpsc::UnboundedReceiver<ClientCommand>,
) {
    let (state, commands) = SharedBridgeState::start(
        Catalog {
            maps: [name.into()],
        },
        world(name),
        snapshot(name),
        WireStatus {
            ok: true,
            frame: 30,
            map_path: name.into(),
            ..Default::default()
        },
    );
    (Arc::new(state), commands)
}

async fn request(host: &Arc<SharedBridgeState<Catalog>>, path: &str, body: &str) -> Value {
    let (mut client, socket) = tokio::io::duplex(4096);
    let service = service_fn(|req| handle_request(req, Arc::clone(host)));
    let server = http1::Builder::new().serve_connection(TokioIo::new(socket), service);
    let send = async {
        let method = if body.is_empty() { "GET" } else { "POST" };
        let request = format!(
            "{method} {path} HTTP/1.1\r\nHost: test\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        client.write_all(request.as_bytes()).await.unwrap();
        let mut reply = String::new();
        client.read_to_string(&mut reply).await.unwrap();
        reply
    };
    let (result, response) = tokio::join!(server, send);
    result.unwrap();
    let (headers, body) = response.split_once("\r\n\r\n").unwrap();
    assert!(headers.starts_with("HTTP/1.1 2"), "{response}");
    serde_json::from_str(body).unwrap()
}

#[tokio::test]
async fn hosts_with_matching_revisions_and_object_ids_do_not_share_state() {
    let (first, mut first_commands) = host("west");
    let (second, mut second_commands) = host("east");
    let mut west = first.event_tx.subscribe();
    let mut east = second.event_tx.subscribe();

    first.publish(
        None,
        next_frame("west"),
        WireStatus {
            ok: true,
            frame: 31,
            map_path: "west".into(),
            ..Default::default()
        },
    );
    assert!(matches!(west.try_recv(), Ok(ServerMessage::Frame { .. })));
    assert!(matches!(
        east.try_recv(),
        Err(broadcast::error::TryRecvError::Empty)
    ));
    for (state, name, tick) in [(&first, "west", 31), (&second, "east", 30)] {
        assert_eq!(request(state, "/api/maps", "").await, json!([name]));
        assert_eq!(request(state, "/api/world", "").await["mapPath"], name);
        assert_eq!(request(state, "/api/status", "").await["mapPath"], name);
        assert_eq!(request(state, "/api/status", "").await["frame"], tick);
        let frame = request(state, "/api/frame", "").await;
        assert_eq!(frame["frame"], tick);
        assert_eq!(frame["fowGrid"]["texelsB64"], name);
        let action = &frame["hud"]["actions"][0];
        assert_eq!(action["sourceId"], 42);
        assert_eq!(action["name"], name);
        assert_eq!(action["target"], "ground");
    }
    let reply = request(
        &second,
        "/api/command",
        r#"{"type":"action","sourceId":42,"name":"east","location":[1,2,3]}"#,
    )
    .await;
    assert_eq!(reply, json!({"ok": true}));
    assert!(matches!(
        first_commands.try_recv(),
        Err(mpsc::error::TryRecvError::Empty)
    ));
    assert!(
        matches!(second_commands.try_recv(), Ok(ClientCommand::Action { source_id: 42, name, location: Some(at), target_id: None }) if name == "east" && at == [1., 2., 3.])
    );
}

#[test]
fn lagged_subscription_recovers_current_world_and_shroud_before_live_deltas() {
    check_lag_recovery(world("west"), snapshot("west"), next_frame("west"));
}

#[test]
fn map_change_identifies_the_new_world_to_the_browser() {
    let message = ServerMessage::WorldChanged {
        world_revision: 42,
        map_path: "east".to_owned(),
    };
    assert_eq!(
        serde_json::to_value(message).unwrap(),
        json!({"kind":"worldChanged","worldRevision":42,"mapPath":"east"})
    );
}
