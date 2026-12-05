//! Fetch the ordered BIG archives supplied by the browser host. The launcher
//! keeps the resulting images owned by one application and shares the backing
//! bytes between its archive readers.
//! The retail install also ships loose skirmish scripts. Add those to the
//! served manifest with `Code/Main/scripts/prepare_browser_skirmish_assets.py`.

use generals_main::assets::archive::ArchiveImage;
use serde::Deserialize;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{Response, Window};

#[derive(Deserialize)]
struct ArchiveSource {
    name: String,
    url: String,
}

async fn fetch(window: &Window, url: &str) -> Result<Response, String> {
    JsFuture::from(window.fetch_with_str(url))
        .await
        .and_then(|value| value.dyn_into::<Response>())
        .map_err(|error| format!("Could not fetch {url}: {error:?}"))
}

async fn body(body: Result<js_sys::Promise, JsValue>, url: &str) -> Result<JsValue, String> {
    let promise = body.map_err(|error| format!("Could not open {url}: {error:?}"))?;
    JsFuture::from(promise)
        .await
        .map_err(|error| format!("Could not read {url}: {error:?}"))
}

pub(super) async fn load_archives() -> Result<Vec<ArchiveImage>, String> {
    const MANIFEST: &str = "generals-assets.json";
    let window = web_sys::window().ok_or("Missing browser window")?;
    let manifest = fetch(&window, MANIFEST).await?;
    if manifest.status() == 404 {
        return Ok(Vec::new());
    }
    if !manifest.ok() {
        return Err(format!("{MANIFEST} returned HTTP {}", manifest.status()));
    }
    let manifest_text = body(manifest.text(), MANIFEST)
        .await?
        .as_string()
        .ok_or("The archive manifest must contain text")?;
    let sources: Vec<ArchiveSource> = serde_json::from_str(&manifest_text)
        .map_err(|error| format!("Invalid {MANIFEST}: {error}"))?;

    // Fetch one archive at a time to release each browser buffer before
    // allocating the next archive in the WebAssembly address space.
    let mut images = Vec::with_capacity(sources.len());
    for ArchiveSource { name, url } in sources {
        let response = fetch(&window, &url).await?;
        if !response.ok() {
            return Err(format!("{url} returned HTTP {}", response.status()));
        }
        let buffer = body(response.array_buffer(), &url).await?;
        let bytes = js_sys::Uint8Array::new(&buffer).to_vec();
        images.push(ArchiveImage {
            name,
            bytes: bytes.into(),
        });
    }
    Ok(images)
}
