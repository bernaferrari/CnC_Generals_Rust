//! Hyper HTTP/1.1 + Tokio-Tungstenite WebSocket server for `GeneralsThree`.

use crate::session::SharedBridgeState;
use crate::wire::{ClientCommand, ServerMessage};
use anyhow::Result;
use futures_util::{SinkExt, StreamExt};
use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use hyper::header::{
    ACCESS_CONTROL_ALLOW_HEADERS, ACCESS_CONTROL_ALLOW_METHODS, ACCESS_CONTROL_ALLOW_ORIGIN,
    CACHE_CONTROL, CONNECTION, CONTENT_TYPE, SEC_WEBSOCKET_ACCEPT, UPGRADE,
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

pub async fn run_http_server(addr: SocketAddr, state: Arc<SharedBridgeState>) -> Result<()> {
    let listener = TcpListener::bind(addr).await?;
    info!("Generals Three Bridge listening on http://{addr}");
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
    h.insert(ACCESS_CONTROL_ALLOW_ORIGIN, "*".parse().unwrap());
    h.insert(
        ACCESS_CONTROL_ALLOW_METHODS,
        "GET, POST, OPTIONS".parse().unwrap(),
    );
    h.insert(
        ACCESS_CONTROL_ALLOW_HEADERS,
        "Content-Type".parse().unwrap(),
    );
    resp
}

fn json_response<T: serde::Serialize>(status: StatusCode, value: &T) -> Response<BoxBody> {
    match serde_json::to_vec(value) {
        Ok(bytes) => {
            let resp = Response::builder()
                .status(status)
                .header(CONTENT_TYPE, "application/json")
                .body(Full::new(Bytes::from(bytes)))
                .unwrap();
            with_cors(resp)
        }
        Err(err) => text_response(StatusCode::INTERNAL_SERVER_ERROR, &err.to_string()),
    }
}

fn text_response(status: StatusCode, body: &str) -> Response<BoxBody> {
    let resp = Response::builder()
        .status(status)
        .header(CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Full::new(Bytes::from(body.to_owned())))
        .unwrap();
    with_cors(resp)
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_param<'a>(query: Option<&'a str>, key: &str) -> Option<&'a str> {
    let q = query?;
    for pair in q.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == key {
                return Some(v);
            }
        }
    }
    None
}

async fn handle_request(
    req: Request<Incoming>,
    state: Arc<SharedBridgeState>,
) -> Result<Response<BoxBody>, Infallible> {
    if req.method() == Method::OPTIONS {
        return Ok(with_cors(
            Response::builder()
                .status(StatusCode::NO_CONTENT)
                .body(Full::new(Bytes::new()))
                .unwrap(),
        ));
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
            return Ok(text_response(StatusCode::BAD_REQUEST, "missing sec-websocket-key"));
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
            .unwrap();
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
                return Ok(text_response(StatusCode::BAD_REQUEST, &format!("invalid command: {err}")));
            }
        }
    }

    let resp = match path.as_str() {
        "/api/status" => {
            let status = state.status.read().clone();
            json_response(StatusCode::OK, &status)
        }
        "/api/world" => {
            let world = state.world.read().clone();
            json_response(StatusCode::OK, &*world)
        }
        "/api/frame" => {
            let frame = state.latest_frame.read().clone();
            json_response(StatusCode::OK, &*frame)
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
                    resp.headers_mut().insert(CACHE_CONTROL, "no-store".parse().unwrap());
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
                    let resp = Response::builder()
                        .status(StatusCode::OK)
                        .header(CONTENT_TYPE, "image/png")
                        .header(CACHE_CONTROL, "public, max-age=3600")
                        .body(Full::new(Bytes::from((*bytes).clone())))
                        .unwrap();
                    with_cors(resp)
                }
                None => text_response(StatusCode::NOT_FOUND, &format!("Texture not found: {name}")),
            }
        }
        _ => text_response(StatusCode::NOT_FOUND, "Not found"),
    };

    Ok(resp)
}

async fn handle_ws<S>(ws: WebSocketStream<S>, state: Arc<SharedBridgeState>)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send,
{
    let (mut sender, mut receiver) = ws.split();
    let mut rx = state.event_tx.subscribe();

    // Immediately send current frame snapshot on connect.
    let initial = ServerMessage::Frame {
        data: Box::new((**state.latest_frame.read()).clone()),
    };
    if let Ok(text) = serde_json::to_string(&initial) {
        if sender.send(Message::Text(text.into())).await.is_err() {
            return;
        }
    }

    loop {
        tokio::select! {
            msg = rx.recv() => {
                match msg {
                    Ok(server_msg) => {
                        if let Ok(text) = serde_json::to_string(&server_msg) {
                            if sender.send(Message::Text(text.into())).await.is_err() {
                                break;
                            }
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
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
