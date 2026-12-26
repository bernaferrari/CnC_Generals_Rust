use crate::{BridgeAssets, Operation, SharedSkirmishAssets, portraits};
use anyhow::{Result, anyhow, bail, ensure};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    Response, StatusCode,
    body::{Bytes, Incoming},
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::TokioIo;
use serde::Deserialize;
use std::{
    convert::Infallible,
    path::{Component, Path},
};
use tokio::{
    net::TcpListener,
    sync::{mpsc, oneshot},
};

type Reply = Response<Full<Bytes>>;
pub struct Request {
    path: String,
    body: Bytes,
    answer: oneshot::Sender<Reply>,
}
pub struct Host {
    shared: SharedSkirmishAssets,
    assets: BridgeAssets,
    revision: u64,
    current: Option<Operation>,
}

#[derive(Deserialize)]
struct Open {
    mission: usize,
    mode: usize,
    save: String,
}
#[derive(Deserialize)]
struct Turn {
    revision: u64,
    steps: u32,
    order: Option<(String, usize, usize, f32, f32)>,
}

impl Host {
    pub fn new(shared: SharedSkirmishAssets, assets: BridgeAssets) -> Self {
        Self {
            shared,
            assets,
            revision: 0,
            current: None,
        }
    }
    pub fn serve(&mut self, mut requests: mpsc::Receiver<Request>) {
        while let Some(req) = requests.blocking_recv() {
            if req.answer.is_closed() {
                continue;
            }
            let reply = self
                .route(&req.path, &req.body)
                .unwrap_or_else(|e| error(StatusCode::BAD_REQUEST, &format!("{e:#}")));
            drop(req.answer.send(reply));
        }
    }
    fn route(&mut self, path: &str, body: &[u8]) -> Result<Reply> {
        match path {
            "/api/catalog" => Ok(reply("application/json", crate::routes::catalog())),
            "/api/open" => {
                let args: Open = serde_json::from_slice(body)?;
                let mut op = Operation::new(
                    &self.shared,
                    &self.assets,
                    self.revision + 1,
                    args.mission,
                    args.mode,
                    &args.save,
                )?;
                let mut data = op.start_info();
                data["update"] = op.snapshot()?;
                self.revision += 1;
                self.current = Some(op);
                Ok(reply("application/json", serde_json::to_vec(&data)?))
            }
            "/api/turn" => {
                let request: Turn = serde_json::from_slice(body)?;
                ensure!(
                    request.revision == self.revision,
                    "Another operation is open. Reload to resume your checkpoint."
                );
                ensure!(request.steps <= 30, "Turn too long");
                let op = self
                    .current
                    .as_mut()
                    .ok_or_else(|| anyhow!("No active mission"))?;
                let accepted = if let Some((cmd, a, b, x, z)) = request.order {
                    let ok = op.order(&cmd, a, b, [x, z]);
                    if ok {
                        op.sync()?
                    }
                    ok
                } else {
                    true
                };
                op.advance(request.steps)?;
                let mut data = op.snapshot()?;
                data["accepted"] = accepted.into();
                Ok(reply("application/json", serde_json::to_vec(&data)?))
            }
            _ => {
                let Some((resource, key)) = path.rsplit_once('/') else {
                    bail!("Invalid asset name")
                };
                let name = key.replace("%20", " ");
                ensure!(
                    !name.contains(['\\', ':']) && !name.contains("..") && name.len() <= 128,
                    "Invalid asset name"
                );
                let asset = match resource {
                    "/api/model" => self
                        .assets
                        .load_model(&name)
                        .map(|m| serde_json::to_vec(&*m))
                        .transpose()?
                        .map(|b| reply("application/json", b)),
                    "/api/texture" => self
                        .assets
                        .load_texture_png(&name)
                        .map(|png| reply("image/png", (*png).clone())),
                    "/api/portrait" => portraits::image(&mut self.assets, name.parse()?)
                        .map(|b| reply("image/png", b)),
                    _ => None,
                };
                Ok(asset
                    .unwrap_or_else(|| error(StatusCode::NOT_FOUND, "Retail asset unavailable")))
            }
        }
    }
}

fn reply(content_type: &'static str, bytes: impl Into<Bytes>) -> Reply {
    Response::builder()
        .header("Content-Type", content_type)
        .header("Cache-Control", "no-store")
        .body(Full::new(bytes.into()))
        .unwrap()
}
fn error(status: StatusCode, msg: &str) -> Reply {
    let mut response = reply("text/plain; charset=utf-8", msg.to_owned());
    *response.status_mut() = status;
    response
}
fn client_file(path: &str) -> Reply {
    let rel = if path == "/" {
        "index.html"
    } else {
        path.trim_start_matches('/')
    };
    let path = Path::new(rel);
    if path
        .components()
        .any(|c| !matches!(c, Component::Normal(_)))
    {
        return error(StatusCode::NOT_FOUND, "Invalid path");
    }
    let mime = match path.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript",
        Some("css") => "text/css",
        Some("mp3") => "audio/mpeg",
        Some("woff") => "font/woff",
        Some("woff2") => "font/woff2",
        Some("svg") => "image/svg+xml",
        _ => return error(StatusCode::NOT_FOUND, "Unknown file"),
    };
    match std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("dist")
            .join(path),
    ) {
        Ok(bytes) => reply(mime, bytes),
        Err(_) => error(
            StatusCode::NOT_FOUND,
            "Build the client first with npm run build",
        ),
    }
}

async fn handle(req: hyper::Request<Incoming>, tx: mpsc::Sender<Request>) -> Reply {
    let path = req.uri().path().to_string();
    if !path.starts_with("/api/") {
        return client_file(&path);
    }
    let write = matches!(path.as_str(), "/api/open" | "/api/turn");
    if write
        && (req.method() != hyper::Method::POST
            || req
                .headers()
                .get("content-type")
                .is_none_or(|v| v != "application/json"))
    {
        return error(StatusCode::METHOD_NOT_ALLOWED, "Expected a JSON POST");
    }
    let Ok(bytes) = Limited::new(req.into_body(), 64 * 1024).collect().await else {
        return error(StatusCode::BAD_REQUEST, "Request body too large");
    };
    let (answer, response) = oneshot::channel();
    if tx
        .send(Request {
            path,
            body: bytes.to_bytes(),
            answer,
        })
        .await
        .is_err()
    {
        return error(StatusCode::SERVICE_UNAVAILABLE, "Skirmish worker stopped");
    }
    response
        .await
        .unwrap_or_else(|_| error(StatusCode::SERVICE_UNAVAILABLE, "Skirmish worker stopped"))
}
pub async fn listen(port: u16, tx: mpsc::Sender<Request>) -> Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    println!("Generals Defense is ready at http://127.0.0.1:{port}/");
    loop {
        let (stream, _) = listener.accept().await?;
        let tx = tx.clone();
        tokio::spawn(async move {
            let service = service_fn(move |r| {
                let tx = tx.clone();
                async move { Ok::<_, Infallible>(handle(r, tx).await) }
            });
            if let Err(e) = http1::Builder::new()
                .serve_connection(TokioIo::new(stream), service)
                .await
                && !e.is_incomplete_message()
            {
                eprintln!("HTTP request failed: {e}");
            }
        });
    }
}
