//! Hyper HTTP/1.1 + Tokio-Tungstenite WebSocket server for `GeneralsThree`.

use crate::wire::{ClientCommand, ServerMessage};
use crate::{AssetSource, SharedBridgeState};
use anyhow::Result;
use futures_util::{SinkExt, StreamExt};
use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use hyper::header::{
    ACCESS_CONTROL_ALLOW_HEADERS, ACCESS_CONTROL_ALLOW_METHODS, ACCESS_CONTROL_ALLOW_ORIGIN,
    CACHE_CONTROL, CONNECTION, CONTENT_TYPE, HeaderValue, SEC_WEBSOCKET_ACCEPT, UPGRADE,
};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use log::{info, warn};
use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::Role;

type BoxBody = Full<Bytes>;

/// Serve a single host until its listener fails or this future is dropped.
pub async fn run_http_server<A: AssetSource>(
    addr: SocketAddr,
    state: Arc<SharedBridgeState<A>>,
) -> Result<()> {
    let listener = TcpListener::bind(addr).await?;
    info!(
        "Generals Three Bridge listening on http://{}",
        listener.local_addr()?
    );
    loop {
        let (stream, peer) = listener.accept().await?;
        let io = TokioIo::new(stream);
        let state = Arc::clone(&state);
        tokio::spawn(async move {
            let service = service_fn(move |req| handle_request(req, Arc::clone(&state)));
            if let Err(err) = http1::Builder::new()
                .serve_connection(io, service)
                .with_upgrades()
                .await
            {
                let msg = err.to_string();
                if !msg.contains("connection reset") && !msg.contains("incomplete message") {
                    warn!("HTTP connection error from {peer}: {msg}");
                }
            }
        });
    }
}

fn with_cors(mut resp: Response<BoxBody>) -> Response<BoxBody> {
    let h = resp.headers_mut();
    h.insert(ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
    h.insert(
        ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, POST, OPTIONS"),
    );
    h.insert(
        ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("Content-Type"),
    );
    resp
}

fn response(status: StatusCode, content_type: &'static str, bytes: Bytes) -> Response<BoxBody> {
    let mut response = Response::new(Full::new(bytes));
    *response.status_mut() = status;
    response
        .headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
    with_cors(response)
}

fn json_response<T: serde::Serialize>(status: StatusCode, value: &T) -> Response<BoxBody> {
    match serde_json::to_vec(value) {
        Ok(bytes) => response(status, "application/json", Bytes::from(bytes)),
        Err(err) => text_response(StatusCode::INTERNAL_SERVER_ERROR, &err.to_string()),
    }
}

fn text_response(status: StatusCode, body: &str) -> Response<BoxBody> {
    response(
        status,
        "text/plain; charset=utf-8",
        Bytes::copy_from_slice(body.as_bytes()),
    )
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex, 16)
        {
            out.push(val);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_param<'a>(query: Option<&'a str>, key: &str) -> Option<&'a str> {
    query?
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find_map(|(k, v)| (k == key).then_some(v))
}

async fn handle_request<A: AssetSource>(
    req: Request<Incoming>,
    state: Arc<SharedBridgeState<A>>,
) -> Result<Response<BoxBody>, Infallible> {
    if req.method() == Method::OPTIONS {
        let mut resp = Response::new(Full::new(Bytes::new()));
        *resp.status_mut() = StatusCode::NO_CONTENT;
        return Ok(with_cors(resp));
    }

    let path = req.uri().path().to_owned();
    let query = req.uri().query().map(str::to_owned);

    // WebSocket upgrade for live frame streaming + command input.
    if path == "/ws"
        && req
            .headers()
            .get(UPGRADE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.eq_ignore_ascii_case("websocket"))
    {
        let ws_key = req
            .headers()
            .get("sec-websocket-key")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let Some(ws_key) = ws_key else {
            return Ok(text_response(
                StatusCode::BAD_REQUEST,
                "missing sec-websocket-key",
            ));
        };
        let accept = derive_accept_key(ws_key.as_bytes());
        let upgrade_fut = hyper::upgrade::on(req);
        let state_ws = Arc::clone(&state);
        tokio::spawn(async move {
            match upgrade_fut.await {
                Ok(upgraded) => {
                    let ws = WebSocketStream::from_raw_socket(
                        TokioIo::new(upgraded),
                        Role::Server,
                        None,
                    )
                    .await;
                    handle_ws(ws, state_ws).await;
                }
                Err(err) => warn!("WebSocket upgrade failed: {err}"),
            }
        });
        let resp = Response::builder()
            .status(StatusCode::SWITCHING_PROTOCOLS)
            .header(UPGRADE, "websocket")
            .header(CONNECTION, "Upgrade")
            .header(SEC_WEBSOCKET_ACCEPT, accept)
            .body(Full::new(Bytes::new()))
            .unwrap_or_else(|_| {
                text_response(StatusCode::BAD_REQUEST, "Invalid WebSocket upgrade")
            });
        return Ok(resp);
    }

    if req.method() == Method::POST && path == "/api/command" {
        let body = match req.collect().await {
            Ok(collected) => collected.to_bytes(),
            Err(err) => return Ok(text_response(StatusCode::BAD_REQUEST, &err.to_string())),
        };
        match serde_json::from_slice::<ClientCommand>(&body) {
            Ok(cmd) => {
                let _ = state.command_tx.send(cmd);
                return Ok(json_response(
                    StatusCode::ACCEPTED,
                    &serde_json::json!({ "ok": true }),
                ));
            }
            Err(err) => {
                return Ok(text_response(
                    StatusCode::BAD_REQUEST,
                    &format!("invalid command: {err}"),
                ));
            }
        }
    }

    let resp = match path.as_str() {
        "/api/status" => {
            let status = state.view.read().status.clone();
            json_response(StatusCode::OK, &status)
        }
        "/api/world" => {
            let world = state.view.read().world.clone();
            json_response(StatusCode::OK, &*world)
        }
        "/api/frame" => {
            let frame = state.view.read().frame.clone();
            json_response(StatusCode::OK, &frame)
        }
        "/api/maps" => {
            let maps = state.assets.lock().list_maps().to_vec();
            json_response(StatusCode::OK, &maps)
        }
        "/api/models" => {
            let filter = query_param(query.as_deref(), "q")
                .map(percent_decode)
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            let limit = query_param(query.as_deref(), "limit")
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(200)
                .min(2000);
            let assets = state.assets.lock();
            let items: Vec<String> = assets
                .list_models()
                .iter()
                .filter(|m| filter.is_empty() || m.to_ascii_lowercase().contains(&filter))
                .take(limit)
                .cloned()
                .collect();
            json_response(StatusCode::OK, &items)
        }
        p if p.starts_with("/api/model/") => {
            let name = percent_decode(&p["/api/model/".len()..]);
            let model = state.assets.lock().load_model(&name);
            match model {
                Some(m) => {
                    let mut resp = json_response(StatusCode::OK, &*m);
                    resp.headers_mut()
                        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
                    resp
                }
                None => text_response(StatusCode::NOT_FOUND, &format!("Model not found: {name}")),
            }
        }
        p if p.starts_with("/api/texture/") => {
            let name = percent_decode(&p["/api/texture/".len()..]);
            let png = state.assets.lock().load_texture_png(&name);
            match png {
                Some(bytes) => {
                    let mut resp =
                        response(StatusCode::OK, "image/png", Bytes::from((*bytes).clone()));
                    resp.headers_mut().insert(
                        CACHE_CONTROL,
                        HeaderValue::from_static("public, max-age=3600"),
                    );
                    resp
                }
                None => text_response(StatusCode::NOT_FOUND, &format!("Texture not found: {name}")),
            }
        }
        _ => text_response(StatusCode::NOT_FOUND, "Not found"),
    };

    Ok(resp)
}

fn subscribe(
    view: &crate::PublishedView,
    events: &tokio::sync::broadcast::Sender<ServerMessage>,
    previous: Option<u64>,
) -> (
    tokio::sync::broadcast::Receiver<ServerMessage>,
    u64,
    Vec<ServerMessage>,
) {
    let revision = view.world.world_revision;
    let mut messages = Vec::with_capacity(2);
    if previous.is_some_and(|old| old != revision) {
        messages.push(view.map_change());
    }
    messages.push(ServerMessage::Frame {
        data: view.frame.clone(),
    });
    (events.subscribe(), revision, messages)
}

async fn handle_ws<S, A: AssetSource>(ws: WebSocketStream<S>, state: Arc<SharedBridgeState<A>>)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send,
{
    let (mut sender, mut receiver) = ws.split();
    let (mut rx, mut revision, mut pending) = subscribe(&state.view.read(), &state.event_tx, None);
    loop {
        for message in pending.drain(..) {
            if let ServerMessage::WorldChanged { world_revision, .. } = &message {
                revision = *world_revision;
            }
            let Ok(text) = serde_json::to_string(&message) else {
                return;
            };
            if sender.send(Message::Text(text.into())).await.is_err() {
                return;
            }
        }
        tokio::select! {
            msg = rx.recv() => {
                use tokio::sync::broadcast::error::RecvError;
                match msg {
                    Ok(message) => pending.push(message),
                    Err(RecvError::Lagged(_)) => {
                        (rx, revision, pending) = subscribe(
                            &state.view.read(), &state.event_tx, Some(revision),
                        );
                    }
                    Err(RecvError::Closed) => break,
                }
            }
            inbound = receiver.next() => {
                match inbound {
                    Some(Ok(Message::Text(text))) => {
                        match serde_json::from_str::<ClientCommand>(&text) {
                            Ok(cmd) => {
                                let _ = state.command_tx.send(cmd);
                            }
                            Err(err) => {
                                let msg = ServerMessage::Error {
                                    message: format!("Invalid command JSON: {err}"),
                                };
                                if let Ok(s) = serde_json::to_string(&msg) {
                                    let _ = sender.send(Message::Text(s.into())).await;
                                }
                            }
                        }
                    }
                    Some(Ok(Message::Ping(data))) => {
                        let _ = sender.send(Message::Pong(data)).await;
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Err(_)) => break,
                    _ => {}
                }
            }
        }
    }
}

/// Exercise slow-subscriber recovery with a host-provided snapshot and delta.
#[cfg(any(test, feature = "test-support"))]
pub fn check_lag_recovery(
    world: Arc<crate::wire::WireWorld>,
    frame: Arc<crate::wire::WireFrame>,
    shared: Arc<crate::wire::WireFrame>,
) {
    use crate::wire;
    // Lose both the map notification and its full shroud in a
    // one-slot queue. Even paused, the new subscription must
    // recover both immediately and never replay the old delta.
    let mut view = crate::PublishedView {
        status: Default::default(),
        world: world.clone(),
        frame: wire::PublishedFrame::new(frame.clone()),
    };
    let (events, _) = tokio::sync::broadcast::channel(1);
    let (mut slow, revision, initial) = subscribe(&view, &events, None);
    assert_eq!(initial.len(), 1);
    let mut replacement = world.clone();
    Arc::make_mut(&mut replacement).world_revision += 1;
    let mut full = frame.clone();
    Arc::make_mut(&mut full).world_revision += 1;
    view.publish(Some(replacement), full, &events);
    let mut partial = shared.clone();
    Arc::make_mut(&mut partial).world_revision += 1;
    view.publish(None, partial.clone(), &events);
    use tokio::sync::broadcast::error::TryRecvError;
    assert!(matches!(slow.try_recv(), Err(TryRecvError::Lagged(2))));
    let (mut resumed, now, messages) = subscribe(&view, &events, Some(revision));
    assert_eq!(now, revision + 1);
    assert!(matches!(&messages[..], [
        wire::ServerMessage::WorldChanged { world_revision, .. },
        wire::ServerMessage::Frame { .. }
    ] if *world_revision == now));
    let recovered = serde_json::to_value(&messages[1]).unwrap();
    assert_eq!(
        recovered["data"]["fowGrid"],
        serde_json::to_value(&frame.fow_grid).unwrap()
    );
    assert_eq!(recovered["data"]["frame"], partial.frame);
    assert!(matches!(resumed.try_recv(), Err(TryRecvError::Empty)));
    view.publish(None, partial, &events);
    let live = serde_json::to_value(resumed.try_recv().unwrap()).unwrap();
    assert!(live["data"].get("fowGrid").is_none());
    assert_eq!(subscribe(&view, &events, Some(now)).2.len(), 1);
}

#[cfg(test)]
mod tests;
