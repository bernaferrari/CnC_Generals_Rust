////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

// WW3D Asset Manager - Port of C++ WW3DAssetManager
// Handles texture and model loading from INI-defined object templates
// Reference: /GeneralsMD/Code/Libraries/Source/WWVegas/WW3D2/assetmgr.cpp

use crate::assets::archive::ArchiveFileSystem;
use crate::assets::ini_parser::{
    AuthoredConditionModelSelection, AuthoredDrawModel, IniParser, ObjectDefinition,
};
use anyhow::Result;
use log::{debug, info, warn};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant;

/// The resolved retail Object INI catalogue: immutable once loaded, so one
/// copy serves every engine loading the same archive content (C++ builds it
/// once per process in `ThingFactory`/`WW3DAssetManager` and never mutates the
/// master templates during a game). Per-game overlays copy on write.
#[derive(Debug, Clone, Default)]
pub struct ObjectCatalog {
    object_definitions: HashMap<String, ObjectDefinition>,
    /// Lowercase -> canonical name lookup for case-insensitive matches
    normalized_name_lookup: HashMap<String, String>,
    /// Texture cache: object_name -> texture_filename
    texture_cache: HashMap<String, String>,
    /// Model cache: object_name -> model_filename
    model_cache: HashMap<String, String>,
}

impl ObjectCatalog {
    fn register_definition_indices(&mut self, name: &str) {
        self.normalized_name_lookup
            .entry(name.trim().to_ascii_lowercase())
            .or_insert_with(|| name.to_string());
    }

    fn resolve(&self, name: &str) -> Option<&ObjectDefinition> {
        self.object_definitions.get(name).or_else(|| {
            let normalized = WW3DAssetManager::normalize_object_key(name);
            let canonical = self.normalized_name_lookup.get(&normalized)?;
            self.object_definitions.get(canonical)
        })
    }

    pub(crate) fn model_name_for_object(&self, name: &str) -> Option<&str> {
        self.model_cache
            .get(name)
            .map(String::as_str)
            .or_else(|| self.resolve(name)?.model_name.as_deref())
    }

    pub(crate) fn select_draw_models_for_object_conditions(
        &self,
        name: &str,
        bits: u128,
    ) -> Option<Vec<AuthoredDrawModel>> {
        self.resolve(name)?.select_draw_models_for_conditions(bits)
    }
}

/// Read-only retail content shared by the engines one host runs (the
/// multi-instance grid hands every instance the same handle through its
/// application channels; a lone `generals` gets a private one). Content is
/// keyed by a fingerprint of the exact source files, so an engine whose
/// archives differ never adopts another engine's catalogue.
#[derive(Clone, Default)]
pub struct SharedRetailContent {
    object_catalog: Arc<Mutex<Option<(u64, Arc<ObjectCatalog>)>>>,
    /// Boot Object projections (rows are `Arc<ObjectDefinition>`; per-game
    /// map overrides replace rows in the engine's own copy).
    object_projections:
        Arc<Mutex<Option<(u64, crate::assets::ReceivingObjectDefinitions)>>>,
    /// Held while one engine builds the catalogue, so engines booting in
    /// parallel wait and adopt it instead of each parsing a private copy.
    catalog_build: Arc<Mutex<()>>,
    /// Decoded archive textures (and their upload on the shared device),
    /// keyed by the exact BIG file + entry + requested name. Archive entries
    /// are immutable, so every engine reading the same entry adopts one copy
    /// (C++ WW3DAssetManager keeps one TextureClass per name per process).
    retail_textures: Arc<Mutex<HashMap<String, SharedRetailTexture>>>,
    /// Uncompressed W3D TextureClasses built from a shared raw payload, keyed
    /// by lowercase name; valid only for that exact payload (pointer-equal).
    #[cfg(not(target_arch = "wasm32"))]
    retail_texture_classes: Arc<
        Mutex<
            HashMap<
                String,
                (
                    Arc<crate::assets::textures::RawTexture>,
                    Arc<ww3d_renderer_3d::texture_system::TextureClass>,
                ),
            >,
        >,
    >,
}

/// One shared archive texture: CPU payload plus, once uploaded, the GPU
/// texture on the device that created it.
#[derive(Clone)]
pub(crate) struct SharedRetailTexture {
    pub(crate) raw: Arc<crate::assets::textures::RawTexture>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) gpu: Option<(wgpu::Device, crate::assets::textures::GPUTexture)>,
}

impl std::fmt::Debug for SharedRetailContent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharedRetailContent").finish_non_exhaustive()
    }
}

/// Fingerprint of an ordered source stream (names and exact bytes).
pub(crate) fn retail_sources_fingerprint<'a>(
    sources: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for (name, content) in sources {
        name.hash(&mut hasher);
        content.hash(&mut hasher);
    }
    hasher.finish()
}

impl SharedRetailContent {
    /// The boot Object projections for this exact source stream, built once
    /// per host while engines booting in parallel wait for it.
    pub(crate) fn object_projections_or_build(
        &self,
        fingerprint: u64,
        build: impl FnOnce() -> Result<crate::assets::ReceivingObjectDefinitions, String>,
    ) -> Result<crate::assets::ReceivingObjectDefinitions, String> {
        let mut slot = self
            .object_projections
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some((key, projections)) = slot.as_ref() {
            if *key == fingerprint {
                info!("✅ Receiving Object projections adopted from the host's shared content");
                return Ok(projections.clone());
            }
        }
        let projections = build()?;
        if slot.is_none() {
            *slot = Some((fingerprint, projections.clone()));
        }
        Ok(projections)
    }

    /// This application's handle (installed by the host, else private).
    pub fn for_current_application() -> Option<Self> {
        game_engine::common::common_services::try_common_services()
            .map(|services| (*services.application.extension(Self::default)).clone())
    }

    /// The shared decoded payload for an archive texture entry.
    pub(crate) fn retail_texture_raw(
        &self,
        key: &str,
    ) -> Option<Arc<crate::assets::textures::RawTexture>> {
        let textures = self.retail_textures.lock().unwrap_or_else(|e| e.into_inner());
        textures.get(key).map(|texture| Arc::clone(&texture.raw))
    }

    /// Publish a decoded archive texture; an engine that raced another keeps
    /// the first published copy.
    pub(crate) fn publish_retail_texture_raw(
        &self,
        key: &str,
        raw: Arc<crate::assets::textures::RawTexture>,
    ) -> Arc<crate::assets::textures::RawTexture> {
        let mut textures = self.retail_textures.lock().unwrap_or_else(|e| e.into_inner());
        Arc::clone(
            &textures
                .entry(key.to_string())
                .or_insert(SharedRetailTexture {
                    raw,
                    #[cfg(not(target_arch = "wasm32"))]
                    gpu: None,
                })
                .raw,
        )
    }

    /// The upload of a shared archive texture on exactly `device`, if any.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn retail_texture_gpu(
        &self,
        key: &str,
        device: &wgpu::Device,
    ) -> Option<crate::assets::textures::GPUTexture> {
        let textures = self.retail_textures.lock().unwrap_or_else(|e| e.into_inner());
        textures
            .get(key)
            .and_then(|texture| texture.gpu.as_ref())
            .filter(|(owner, _)| owner == device)
            .map(|(_, gpu)| gpu.clone())
    }

    /// Publish the upload of a shared archive texture (first upload wins).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn publish_retail_texture_gpu(
        &self,
        key: &str,
        device: &wgpu::Device,
        gpu: &crate::assets::textures::GPUTexture,
    ) {
        let mut textures = self.retail_textures.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(texture) = textures.get_mut(key) {
            if texture.gpu.is_none() {
                texture.gpu = Some((device.clone(), gpu.clone()));
            }
        }
    }

    /// The TextureClass built from exactly `raw`, or build and publish one.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn retail_texture_class_or_build<E>(
        &self,
        key: &str,
        raw: &Arc<crate::assets::textures::RawTexture>,
        build: impl FnOnce() -> std::result::Result<Arc<ww3d_renderer_3d::texture_system::TextureClass>, E>,
    ) -> std::result::Result<Arc<ww3d_renderer_3d::texture_system::TextureClass>, E> {
        {
            let classes = self.retail_texture_classes.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((owner, class)) = classes.get(key) {
                if Arc::ptr_eq(owner, raw) {
                    return Ok(Arc::clone(class));
                }
            }
        }
        let class = build()?;
        let mut classes = self.retail_texture_classes.lock().unwrap_or_else(|e| e.into_inner());
        match classes.get(key) {
            Some((owner, existing)) if Arc::ptr_eq(owner, raw) => Ok(Arc::clone(existing)),
            Some(_) => Ok(class),
            None => {
                classes.insert(key.to_string(), (Arc::clone(raw), Arc::clone(&class)));
                Ok(class)
            }
        }
    }

    // WebGPU handles stay in the browser's existing asset and renderer caches.
    // The application channel still shares the decoded raw content on wasm.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn retail_texture_gpu(
        &self,
        _key: &str,
        _device: &wgpu::Device,
    ) -> Option<crate::assets::textures::GPUTexture> {
        None
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn publish_retail_texture_gpu(
        &self,
        _key: &str,
        _device: &wgpu::Device,
        _gpu: &crate::assets::textures::GPUTexture,
    ) {
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn retail_texture_class_or_build<E>(
        &self,
        _key: &str,
        _raw: &Arc<crate::assets::textures::RawTexture>,
        build: impl FnOnce() -> std::result::Result<
            Arc<ww3d_renderer_3d::texture_system::TextureClass>,
            E,
        >,
    ) -> std::result::Result<Arc<ww3d_renderer_3d::texture_system::TextureClass>, E> {
        build()
    }

    fn begin_catalog_build(&self) -> std::sync::MutexGuard<'_, ()> {
        self.catalog_build.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn catalog_for(&self, fingerprint: u64) -> Option<Arc<ObjectCatalog>> {
        let slot = self.object_catalog.lock().unwrap_or_else(|e| e.into_inner());
        slot.as_ref()
            .filter(|(key, _)| *key == fingerprint)
            .map(|(_, catalog)| Arc::clone(catalog))
    }

    fn publish_catalog(&self, fingerprint: u64, catalog: &Arc<ObjectCatalog>) {
        let mut slot = self.object_catalog.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_none() {
            *slot = Some((fingerprint, Arc::clone(catalog)));
        }
    }
}

/// WW3D Asset Manager - Manages object definitions and their associated assets
/// Equivalent to C++ WW3DAssetManager::Get_Texture() and object template system
pub struct WW3DAssetManager {
    /// Resolved object definitions and their lookups (shared read-only).
    catalog: Arc<ObjectCatalog>,

    /// INI parser instance (its raw definitions are dropped after loading)
    ini_parser: IniParser,

    /// Whether INI files have been loaded
    initialized: bool,
}

/// Files smaller than this stay whole-file work items.  Above it, cleanly
/// independent Object blocks can become additional parallel work items; the
/// value is deliberately much larger than a chunk so tiny INIs do not pay
/// split/merge scheduling costs.
#[cfg(not(target_arch = "wasm32"))]
const OBJECT_INI_INTRA_FILE_PARALLEL_MIN_BYTES: usize = 96 * 1024;

/// Target contiguous source bytes per intra-file parse unit.  A single very
/// large Object remains indivisible, but normal faction objects are small
/// enough that this still leaves workers several independently parseable
/// definitions per unit.
#[cfg(not(target_arch = "wasm32"))]
const OBJECT_INI_PARALLEL_CHUNK_TARGET_BYTES: usize = 64 * 1024;

/// One cleanly closed top-level Object/ChildObject/ObjectReskin extent.
/// Line and byte offsets refer to the complete original file.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ObjectIniBlockExtent {
    start_line: usize,
    start_byte: usize,
    end_byte: usize,
}

/// A contiguous group of top-level object blocks, parsed as one work item.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ObjectIniChunkExtent {
    start_line: usize,
    start_byte: usize,
    end_byte: usize,
}

/// One schedulable parse item. Whole small files use `line_number_base == 0`
/// and span their entire source; split chunks are byte extents of the exact
/// original text, so nothing is copied or normalized before parsing.
#[cfg(not(target_arch = "wasm32"))]
struct ObjectIniWorkUnit {
    file_index: usize,
    chunk_index: usize,
    start_byte: usize,
    end_byte: usize,
    line_number_base: usize,
    weight: usize,
}

#[cfg(not(target_arch = "wasm32"))]
const OBJECT_INI_FIELD_SUBBLOCK_TOKENS: &[&str] = &[
    "armorset",
    "weaponset",
    "prerequisites",
    "behavior",
    "body",
    "draw",
    "clientupdate",
    "addmodule",
    "replacemodule",
    "inheritablemodule",
    "overrideablebylikekind",
    "unitspecificsounds",
    "unitspecificfx",
];

#[cfg(not(target_arch = "wasm32"))]
const OBJECT_INI_MODULE_FIELD_SUBBLOCK_TOKENS: &[&str] = &[
    "defaultconditionstate",
    "conditionstate",
    "transitionstate",
    "turret",
    "altturret",
    "attackareadecal",
    "targetingreticledecal",
    "griddecaltemplate",
    "deliverydecal",
];

#[cfg(not(target_arch = "wasm32"))]
const OBJECT_INI_MODULE_ASSIGNMENT_SUBBLOCK_TOKENS: &[&str] =
    &["conditionstate", "transitionstate"];

#[cfg(not(target_arch = "wasm32"))]
fn ini_token_is(field: &str, tokens: &[&str]) -> bool {
    tokens
        .iter()
        .any(|token| field.eq_ignore_ascii_case(token))
}

/// Mirror the block-opening token grammar used by Common's
/// `capture_object_block_properties`.  The scanner is intentionally
/// conservative: it only needs to prove that an Object extent is balanced;
/// the real parser still performs all semantic interpretation.
#[cfg(not(target_arch = "wasm32"))]
fn object_ini_line_starts_subblock(line: &str, depth: usize) -> bool {
    if let Some((key, _value)) = line.split_once('=') {
        let key = key.trim();
        return ini_token_is(key, OBJECT_INI_FIELD_SUBBLOCK_TOKENS)
            || (depth > 0
                && ini_token_is(
                    key,
                    OBJECT_INI_MODULE_ASSIGNMENT_SUBBLOCK_TOKENS,
                ));
    }

    let first_token = line.split_whitespace().next().unwrap_or("");
    ini_token_is(first_token, OBJECT_INI_FIELD_SUBBLOCK_TOKENS)
        || (depth > 0
            && ini_token_is(
                first_token,
                OBJECT_INI_MODULE_FIELD_SUBBLOCK_TOKENS,
            ))
}

/// Scan one file once and return object segment extents, or `None` when the
/// file is outside the safely separable grammar.
///
/// Segment design (equivalence argument): the object INI parser is a flat
/// state machine that is memoryless outside object definitions.  Every
/// Object/ChildObject/ObjectReskin header line resets all parser state and
/// starts a fresh capture, no matter where it appears; non-object lines with
/// no open object are ignored entirely.  A segment therefore spans one object
/// header up to the line before the next object header, including any
/// interspersed non-object noise (ObjectCreationList and friends are noise to
/// this parser).  Cutting chunks exactly at header boundaries replicates the
/// serial parse bit-for-bit:
///
/// - capture_body runs once at the header as a deterministic forward scan, so
///   captured content does not depend on when the object is flushed;
/// - the end-of-chunk lookahead in is_object_terminator resolves exactly like
///   end-of-file (`true`), matching the serial lookahead that sees the next
///   object header (also `true`), and when noise intervenes both scans see
///   the same noise line (`false`);
/// - the parser's end-of-input flush emits a pending object exactly like the
///   next-header flush, so the final object of every chunk is retained;
/// - noise lines that the serial parse would absorb into a still-open object
///   are inside the same segment, because segments extend to the next header.
///
/// The one divergence hazard is an object whose capture never terminates
/// before the next object header (overlapping or unterminated objects): the
/// serial capture scan would then read into the following object while a
/// chunk-bounded scan cannot.  Such files are rejected here and keep the
/// exact legacy whole-file path.
#[cfg(not(target_arch = "wasm32"))]
fn scan_object_ini_block_extents(content: &str) -> Option<Vec<ObjectIniBlockExtent>> {
    // Pass 1: locate every object header line with byte/line positions.  The
    // flat parser treats every header-shaped line as an object start even
    // inside foreign blocks, so this scan is deliberately context-free.
    let mut headers: Vec<(usize, usize)> = Vec::new();
    let mut byte_offset = 0usize;
    let mut line_index = 0usize;
    let mut line_positions: Vec<(usize, usize, usize)> = Vec::new();

    for part in content.split_inclusive('\n') {
        let without_lf = part.strip_suffix('\n').unwrap_or(part);
        let line_text = without_lf.strip_suffix('\r').unwrap_or(without_lf);
        let line_start = byte_offset;
        let line_end = line_start + line_text.len();
        byte_offset += part.len();

        let trimmed = IniParser::strip_inline_comment(line_text.trim()).trim();
        let ignorable = trimmed.is_empty()
            || trimmed.starts_with(';')
            || trimmed.starts_with("//")
            || trimmed.starts_with('#');
        if !ignorable && IniParser::is_object_header(trimmed) {
            headers.push((line_index, line_start));
        }
        line_positions.push((line_index, line_start, line_end));
        line_index += 1;
    }

    if headers.len() < 2 {
        // Nothing worth parallelizing: zero or one object.  Whole-file parse
        // is trivially correct and keeps the scheduling simple.
        return None;
    }

    // Pass 2: for every object, mirror the capture kernel's depth scan and
    // require a depth-0 `End` strictly before the next object header.  The
    // kernel treats any first-token `End` as a terminator (including retail's
    // stray `End Upgrade_AmericaHallfireDrone` notes), so this scan does too.
    let total_lines = line_positions.len();
    for (order, &(header_line, _)) in headers.iter().enumerate() {
        let boundary_line = if order + 1 < headers.len() {
            headers[order + 1].0
        } else {
            total_lines
        };
        let mut depth = 0usize;
        let mut terminated = false;
        for &(line_no, _, _) in line_positions
            .iter()
            .skip(header_line + 1)
            .take_while(|&&(line_no, _, _)| line_no < boundary_line)
        {
            let _ = line_no;
            let line_text = &content[line_positions[line_no].1..line_positions[line_no].2];
            let trimmed = IniParser::strip_inline_comment(line_text.trim()).trim();
            if trimmed.is_empty()
                || trimmed.starts_with(';')
                || trimmed.starts_with("//")
                || trimmed.starts_with('#')
            {
                continue;
            }
            let first_token = trimmed.split_whitespace().next().unwrap_or("");
            if first_token.eq_ignore_ascii_case("End") {
                if depth == 0 {
                    terminated = true;
                    break;
                }
                depth -= 1;
                continue;
            }
            if object_ini_line_starts_subblock(trimmed, depth) {
                depth += 1;
            }
        }
        if !terminated {
            return None;
        }
    }

    // Segments: [header_i, header_{i+1}); the final segment runs to EOF.  The
    // first segment extends to byte 0 so chunks tile the exact source bytes
    // contiguously (leading noise rides with the first object).
    let mut segments = Vec::with_capacity(headers.len());
    for (order, &(header_line, header_byte)) in headers.iter().enumerate() {
        let start_line = if order == 0 { 0 } else { header_line };
        let start_byte = if order == 0 { 0 } else { header_byte };
        let end_byte = if order + 1 < headers.len() {
            headers[order + 1].1
        } else {
            content.len()
        };
        segments.push(ObjectIniBlockExtent {
            start_line,
            start_byte,
            end_byte,
        });
    }
    Some(segments)
}

#[cfg(not(target_arch = "wasm32"))]
fn group_object_ini_blocks(
    blocks: &[ObjectIniBlockExtent],
) -> Vec<ObjectIniChunkExtent> {
    let mut chunks = Vec::new();
    let mut current: Option<(usize, usize, usize)> = None;

    for block in blocks {
        match current {
            Some((start_line, start_byte, end_byte))
                if block.end_byte.saturating_sub(start_byte)
                    > OBJECT_INI_PARALLEL_CHUNK_TARGET_BYTES =>
            {
                // Close before this block.  The resulting chunks stay near
                // the target instead of target-plus-one-largest-object,
                // while an individual oversized Object still remains one
                // indivisible chunk.
                chunks.push(ObjectIniChunkExtent {
                    start_line,
                    start_byte,
                    end_byte,
                });
                current = Some((block.start_line, block.start_byte, block.end_byte));
            }
            Some((start_line, start_byte, _)) => {
                current = Some((start_line, start_byte, block.end_byte));
            }
            None => {
                current = Some((block.start_line, block.start_byte, block.end_byte));
            }
        }
    }

    if let Some((start_line, start_byte, end_byte)) = current {
        chunks.push(ObjectIniChunkExtent {
            start_line,
            start_byte,
            end_byte,
        });
    }
    chunks
}

/// Build longest-processing-time schedulable units.  Large files that scan
/// as pure, balanced object streams contribute contiguous block groups;
/// every other file remains one whole-file unit exactly as before.
#[cfg(not(target_arch = "wasm32"))]
fn object_ini_work_units(sources: &[(&String, String)]) -> Vec<ObjectIniWorkUnit> {
    let mut units = Vec::new();
    for (file_index, (ini_file, content)) in sources.iter().enumerate() {
        let mut split_chunks = Vec::new();
        if content.len() >= OBJECT_INI_INTRA_FILE_PARALLEL_MIN_BYTES {
            if let Some(blocks) = scan_object_ini_block_extents(content) {
                if blocks.len() > 1 {
                    let chunks = group_object_ini_blocks(&blocks);
                    if chunks.len() > 1 {
                        split_chunks = chunks;
                    }
                }
            }
        }

        if split_chunks.is_empty() {
            units.push(ObjectIniWorkUnit {
                file_index,
                chunk_index: 0,
                start_byte: 0,
                end_byte: content.len(),
                line_number_base: 0,
                weight: content.len(),
            });
            continue;
        }

        let chunk_count = split_chunks.len();
        debug!(
            "🧵 Split object INI {} into {} parallel chunks",
            ini_file, chunk_count
        );
        for (chunk_index, chunk) in split_chunks.into_iter().enumerate() {
            units.push(ObjectIniWorkUnit {
                file_index,
                chunk_index,
                start_byte: chunk.start_byte,
                end_byte: chunk.end_byte,
                line_number_base: chunk.start_line,
                weight: chunk.end_byte.saturating_sub(chunk.start_byte),
            });
        }
    }
    units
}

#[cfg(not(target_arch = "wasm32"))]
fn fold_object_ini_work_results(
    source_count: usize,
    indexed: Vec<(usize, usize, IniParser, usize, Vec<String>)>,
) -> Vec<(IniParser, usize, Vec<String>)> {
    let mut rows_by_file: Vec<Vec<(usize, IniParser, usize, Vec<String>)>> =
        (0..source_count).map(|_| Vec::new()).collect();
    for (file_index, chunk_index, parser, loaded, errors) in indexed {
        rows_by_file[file_index].push((chunk_index, parser, loaded, errors));
    }

    let mut results = Vec::with_capacity(source_count);
    for mut rows in rows_by_file {
        rows.sort_by_key(|(chunk_index, ..)| *chunk_index);
        let mut parser = IniParser::new();
        let mut loaded = 0usize;
        let mut errors = Vec::new();
        let mut failed = false;

        for (_, chunk_parser, chunk_loaded, chunk_errors) in rows {
            if failed {
                break;
            }
            // Merge even the erroring chunk: serial parsing retains objects
            // completed before parse_ini_content returns Err, while later
            // source order is unreachable and therefore intentionally omitted.
            parser.merge_definitions(chunk_parser.into_definitions());
            if let Some(error) = chunk_errors.into_iter().next() {
                errors.push(error);
                failed = true;
                loaded = 0;
            } else {
                loaded += chunk_loaded;
            }
        }
        results.push((parser, loaded, errors));
    }
    results
}

impl WW3DAssetManager {
    /// Create a new WW3D Asset Manager
    pub fn new() -> Self {
        Self {
            catalog: Arc::new(ObjectCatalog::default()),
            ini_parser: IniParser::new(),
            initialized: false,
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn parse_object_ini_chunk(sources: &[(&String, String)]) -> (IniParser, usize, Vec<String>) {
        let mut parser = IniParser::new();
        let mut loaded = 0;
        let mut errors = Vec::new();
        for (ini_file, content) in sources {
            match parser.parse_ini_content(content, ini_file) {
                Ok(count) => {
                    debug!("✅ Loaded {} objects from {}", count, ini_file);
                    loaded += count;
                }
                Err(error) => errors.push(format!("{ini_file}: {error}")),
            }
        }
        (parser, loaded, errors)
    }

    #[cfg(target_arch = "wasm32")]
    fn parse_object_ini_sources(
        sources: &[(&String, String)],
    ) -> Vec<(IniParser, usize, Vec<String>)> {
        // Browser WASM runs on one thread and cannot spawn native workers.
        vec![Self::parse_object_ini_chunk(sources)]
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn parse_object_ini_sources(
        sources: &[(&String, String)],
    ) -> Vec<(IniParser, usize, Vec<String>)> {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let work_units = object_ini_work_units(sources);
        let worker_count = std::thread::available_parallelism()
            .map(|count| count.get())
            .unwrap_or(4)
            .min(work_units.len().max(1));
        // Longest-processing-time-first scheduling now operates on parse
        // units, not just files.  A large clean faction INI contributes
        // several contiguous Object-block units, so its final large chunk no
        // longer forms one serial tail while the other workers idle.  Small,
        // mixed, or malformed files remain indivisible whole-file units.
        let mut schedule: Vec<usize> = (0..work_units.len()).collect();
        schedule.sort_by_key(|&idx| std::cmp::Reverse(work_units[idx].weight));
        let schedule = &schedule;
        let work_units_ref = &work_units;
        let next = AtomicUsize::new(0);
        let next_ref = &next;
        std::thread::scope(|scope| {
            let handles: Vec<_> = (0..worker_count)
                .map(|_| {
                    scope.spawn(move || {
                        let mut local = Vec::new();
                        loop {
                            let ticket = next_ref.fetch_add(1, Ordering::Relaxed);
                            if ticket >= schedule.len() {
                                break;
                            }
                            let unit = &work_units_ref[schedule[ticket]];
                            let (ini_file, content) = &sources[unit.file_index];
                            let text = &content[unit.start_byte..unit.end_byte];
                            let mut parser = IniParser::new();
                            let mut errors = Vec::new();
                            let mut loaded = 0usize;
                            let lines: Vec<&str> = text.lines().collect();
                            match parser.parse_ini_lines_with_overrides(
                                &lines,
                                ini_file,
                                false,
                                unit.line_number_base,
                            ) {
                                Ok(count) => {
                                    debug!(
                                        "✅ Loaded {} objects from {}",
                                        count, ini_file
                                    );
                                    loaded = count;
                                }
                                Err(error) => {
                                    errors.push(format!("{ini_file}: {error}"))
                                }
                            }
                            local.push((
                                unit.file_index,
                                unit.chunk_index,
                                parser,
                                loaded,
                                errors,
                            ));
                        }
                        local
                    })
                })
                .collect();
            let mut indexed: Vec<(usize, usize, IniParser, usize, Vec<String>)> = handles
                .into_iter()
                .filter_map(|handle| handle.join().ok())
                .flatten()
                .collect();
            // Fold chunks back in exact source order: first by file, then by
            // block group inside that file.  This is the same last-wins write
            // order as the serial whole-file parser.
            indexed.sort_by_key(|(file_index, chunk_index, ..)| (*file_index, *chunk_index));
            fold_object_ini_work_results(sources.len(), indexed)
        })
    }

    /// Initialize by loading all object INI files from INIZH.big
    /// Matches C++ behavior of loading object templates at startup
    pub async fn initialize(&mut self, archive_system: &mut ArchiveFileSystem) -> Result<()> {
        if self.initialized {
            warn!("WW3DAssetManager already initialized");
            return Ok(());
        }

        info!("Initializing WW3DAssetManager - Loading INI object definitions from INIZH.big");

        // Discover available object INIs directly from mounted archives.
        // This avoids stale hardcoded names and keeps parity with mods/expansions.
        let object_ini_files = Self::discover_object_ini_files(archive_system);

        // Read every source first: the fingerprint over the exact bytes
        // decides whether a catalogue this host already built applies.
        let total_files = object_ini_files.len();
        let read_start = Instant::now();
        let mut sources: Vec<(&String, String)> = Vec::with_capacity(total_files);
        for (idx, ini_file) in object_ini_files.iter().enumerate() {
            debug!(
                "📄 Loading INI file {}/{}: {}",
                idx + 1,
                total_files,
                ini_file
            );
            match archive_system.open_file(ini_file).await {
                Ok(data) => match String::from_utf8(data) {
                    Ok(content) => sources.push((ini_file, content)),
                    Err(_) => warn!("⚠️ Failed to decode {} as UTF-8", ini_file),
                },
                Err(e) => {
                    // File not found or other error - continue with next
                    debug!("File not found or not accessible: {}: {}", ini_file, e);
                }
            }
        }
        info!(
            "⏱️ bootstage ww3d.source_read completed in {:.2}ms",
            read_start.elapsed().as_secs_f64() * 1000.0
        );
        let fingerprint = retail_sources_fingerprint(
            sources
                .iter()
                .map(|(name, content)| (name.as_str(), content.as_str())),
        );
        let shared = SharedRetailContent::for_current_application();
        let _building = shared.as_ref().map(SharedRetailContent::begin_catalog_build);
        if let Some(catalog) = shared.as_ref().and_then(|s| s.catalog_for(fingerprint)) {
            info!(
                "✅ WW3DAssetManager adopted the host's shared catalogue ({} objects)",
                catalog.object_definitions.len()
            );
            self.catalog = catalog;
            self.initialized = true;
            return Ok(());
        }

        let parse_start = Instant::now();
        let chunk_results = Self::parse_object_ini_sources(&sources);
        let parse_elapsed = parse_start.elapsed().as_secs_f64() * 1000.0;
        info!("⏱️ bootstage ww3d.object_parse completed in {parse_elapsed:.2}ms");
        let merge_start = Instant::now();
        let mut total_objects_loaded = 0;
        let mut failed_files = 0usize;
        for (local_parser, chunk_loaded, errors) in chunk_results {
            failed_files += errors.len();
            for error in errors {
                warn!("⚠️ Failed to parse {}", error);
            }
            total_objects_loaded += chunk_loaded;
            self.ini_parser
                .merge_definitions(local_parser.into_definitions());
        }
        let files_processed = sources.len().saturating_sub(failed_files);
        drop(sources);
        info!(
            "⏱️ bootstage ww3d.definition_merge completed in {:.2}ms",
            merge_start.elapsed().as_secs_f64() * 1000.0
        );
        let inheritance_start = Instant::now();

        // Resolve inheritance from the parser's raw definitions, then drop
        // the parser's copy: only the resolved catalogue is ever read.
        let raw_definitions: HashMap<String, ObjectDefinition> = std::mem::replace(
            &mut self.ini_parser,
            IniParser::new(),
        )
        .get_all_definitions()
        .iter()
        .map(|(name, def)| (name.clone(), def.clone()))
        .collect();
        // Inheritance resolution is a pure deterministic function of each
        // object's name given the fixed raw table: memoization is only a
        // recompute cache, never an input.  That makes resolution safe to
        // parallelize with per-worker memos, exactly preserving the serial
        // recursion's output.  The default-template lookup is hoisted out of
        // the per-object path (it was a linear scan per object before).
        let default_template_name = raw_definitions
            .keys()
            .find(|key| Self::is_default_thing_template_name(key))
            .cloned();
        let mut resolved_definitions =
            Self::resolve_inherited_definitions_parallel(&raw_definitions, &default_template_name);
        drop(raw_definitions);
        info!(
            "⏱️ bootstage ww3d.inheritance_resolve completed in {:.2}ms",
            inheritance_start.elapsed().as_secs_f64() * 1000.0
        );
        let catalog_start = Instant::now();

        let mut definitions: Vec<(String, ObjectDefinition)> =
            resolved_definitions.into_iter().collect();
        definitions.sort_by(|a, b| a.0.cmp(&b.0));

        let mut catalog = ObjectCatalog::default();
        for (name, def) in definitions {
            catalog.register_definition_indices(&name);
            // Build texture and model caches for quick lookup
            if let Some(model) = &def.model_name {
                catalog.model_cache.insert(name.clone(), model.clone());
            }
            if let Some(texture) = def.get_primary_texture() {
                catalog.texture_cache.insert(name.clone(), texture.to_string());
            }
            catalog.object_definitions.insert(name, def);
        }
        self.catalog = Arc::new(catalog);
        info!(
            "⏱️ bootstage ww3d.catalog_build completed in {:.2}ms",
            catalog_start.elapsed().as_secs_f64() * 1000.0
        );
        if let Some(shared) = &shared {
            shared.publish_catalog(fingerprint, &self.catalog);
        }

        info!(
            "✅ WW3DAssetManager initialized: Loaded {} objects from {} INI files",
            total_objects_loaded, files_processed
        );

        self.initialized = true;
        Ok(())
    }


    /// Parallel inheritance resolution.  Resolution is a pure deterministic
    /// function of each object name given the fixed raw table — memoization
    /// is a recompute cache, never an input — so per-worker memos reproduce
    /// the serial recursion exactly while chains resolve concurrently.
    #[cfg(not(target_arch = "wasm32"))]
    fn resolve_inherited_definitions_parallel(
        raw_definitions: &HashMap<String, ObjectDefinition>,
        default_template_name: &Option<String>,
    ) -> HashMap<String, ObjectDefinition> {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let mut names: Vec<&String> = raw_definitions.keys().collect();
        names.sort();
        let cursor = AtomicUsize::new(0);
        let worker_count = std::thread::available_parallelism()
            .map(|count| count.get())
            .unwrap_or(4)
            .min(8);
        let default_ref = default_template_name.as_deref();

        let results: Vec<Vec<(String, ObjectDefinition)>> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..worker_count)
                .map(|_| {
                    scope.spawn(|| {
                        let mut memo: HashMap<String, ObjectDefinition> = HashMap::new();
                        loop {
                            let index = cursor.fetch_add(1, Ordering::Relaxed);
                            let Some(&name) = names.get(index) else {
                                break;
                            };
                            let mut stack = HashSet::new();
                            if let Some(definition) = Self::resolve_inherited_definition_with_default(
                                name,
                                raw_definitions,
                                &mut memo,
                                &mut stack,
                                default_ref,
                            ) {
                                // The memo doubles as the worker output exactly
                                // like the serial shared map — no extra clone.
                                memo.insert(name.clone(), definition);
                            }
                        }
                        memo.into_iter().collect::<Vec<_>>()
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|handle| handle.join().expect("inheritance resolution worker panicked"))
                .collect()
        });

        let mut resolved = HashMap::with_capacity(raw_definitions.len());
        for worker in results {
            for (name, definition) in worker {
                resolved.insert(name, definition);
            }
        }
        resolved
    }

    /// wasm stays on the serial recursive walk; the memo is shared exactly
    /// like the legacy loop because there is only one thread.
    #[cfg(target_arch = "wasm32")]
    fn resolve_inherited_definitions_parallel(
        raw_definitions: &HashMap<String, ObjectDefinition>,
        default_template_name: &Option<String>,
    ) -> HashMap<String, ObjectDefinition> {
        let mut resolved_definitions = HashMap::with_capacity(raw_definitions.len());
        for name in raw_definitions.keys() {
            let mut stack = HashSet::new();
            if let Some(definition) = Self::resolve_inherited_definition_with_default(
                name,
                raw_definitions,
                &mut resolved_definitions,
                &mut stack,
                default_template_name.as_deref(),
            ) {
                resolved_definitions.insert(name.clone(), definition);
            }
        }
        resolved_definitions
    }

    fn resolve_inherited_definition_with_default(
        name: &str,
        raw_definitions: &HashMap<String, ObjectDefinition>,
        resolved_definitions: &mut HashMap<String, ObjectDefinition>,
        stack: &mut HashSet<String>,
        default_template_name: Option<&str>,
    ) -> Option<ObjectDefinition> {
        if let Some(existing) = resolved_definitions.get(name) {
            return Some(existing.clone());
        }

        let raw = raw_definitions.get(name)?.clone();
        if !stack.insert(name.to_string()) {
            warn!(
                "Detected cyclic object inheritance while resolving '{}'",
                name
            );
            return Some(raw);
        }

        let resolved = if let Some(parent_name) = raw.parent_name.as_deref() {
            if let Some(parent) = Self::resolve_inherited_definition_with_default(
                parent_name,
                raw_definitions,
                resolved_definitions,
                stack,
                default_template_name,
            ) {
                Self::merge_definition_inheritance(parent, raw)
            } else {
                raw
            }
        } else if !Self::is_default_thing_template_name(name) {
            // C++ ThingFactory::newTemplate copies DefaultThingTemplate
            // into every new object before parse. ChildObject/ObjectReskin
            // already inherit that copy through their named parent.
            if let Some(default_name) = default_template_name {
                if let Some(default) = Self::resolve_inherited_definition_with_default(
                    default_name,
                    raw_definitions,
                    resolved_definitions,
                    stack,
                    default_template_name,
                ) {
                    Self::merge_default_thing_template(default, raw)
                } else {
                    raw
                }
            } else {
                raw
            }
        } else {
            raw
        };

        stack.remove(name);
        Some(resolved)
    }

    pub(crate) fn merge_definition_inheritance(
        mut parent: ObjectDefinition,
        child: ObjectDefinition,
    ) -> ObjectDefinition {
        let source_declarations = ObjectDefinition::inherited_source_declarations(&parent, &child);
        let initial_context = parent.client_module_parse_context;
        parent.source_declarations = source_declarations;
        parent.name = child.name.clone();
        parent.parent_name = child.parent_name.clone();
        let child_behavior_operation_history = child.behavior_module_operations.clone();
        let surviving_copied = {
            let clearing_operations = child.behavior_operations_for_clearing();
            ObjectDefinition::surviving_copied_default_behavior_modules(
                &parent.behavior_modules,
                &parent.copied_default_behavior_modules,
                clearing_operations.as_ref(),
                initial_context,
            )
        };

        if !child.object_type.is_empty() {
            parent.object_type = child.object_type;
        }
        if !child.display_name.is_empty() {
            parent.display_name = child.display_name;
        }
        if child.model_name.is_some() {
            parent.model_name = child.model_name;
        }
        if child.draw_module.is_some() {
            parent.draw_module = child.draw_module;
        }
        let inherited_draw_modules = parent.draw_modules.clone();
        let authored_draw_modules = child.draw_modules.clone();
        // Uncaptured programmatic definitions retain the compatibility policy.
        if !child.draw_modules.is_empty() {
            parent.draw_modules = child.draw_modules;
        }
        let inherited_client_modules = std::mem::take(&mut parent.client_modules);
        parent.client_module_operations = child.client_module_operations.clone();

        if !parent.copied_default_behavior_modules.is_empty() {
            let copied_tags = parent
                .copied_default_behavior_modules
                .iter()
                .map(|copied| copied.module_tag.clone())
                .collect::<Vec<_>>();
            parent.behavior_modules.retain(|module| {
                let Some(tag) = module.module_tag.as_deref() else {
                    return true;
                };
                let copied = copied_tags
                    .iter()
                    .any(|copied| copied.eq_ignore_ascii_case(tag));
                !copied
                    || surviving_copied
                        .iter()
                        .any(|copied| copied.module_tag.eq_ignore_ascii_case(tag))
            });
            parent.copied_default_behavior_modules = surviving_copied;
        }
        parent.behavior_module_operations = child_behavior_operation_history;
        // Behavior module tags are the C++ INI override identity.  A child
        // with the same tag replaces that one parent module in place; a new
        // tag appends in source order.  Merging only raw field names would
        // cross-contaminate unrelated modules such as DockUpdate and Contain.
        for child_module in child.behavior_modules {
            if let Some(child_tag) = child_module.module_tag.as_deref() {
                if let Some(index) = parent.behavior_modules.iter().position(|parent_module| {
                    parent_module
                        .module_tag
                        .as_deref()
                        .is_some_and(|parent_tag| parent_tag.eq_ignore_ascii_case(child_tag))
                }) {
                    parent.copied_default_behavior_modules.retain(|copied| {
                        !copied.module_tag.eq_ignore_ascii_case(child_tag)
                    });
                    parent.behavior_modules[index] = child_module;
                    continue;
                }
            }
            parent.behavior_modules.push(child_module);
        }
        if child.armor_type.is_some() {
            parent.armor_type = child.armor_type;
        }
        if child.hit_points.is_some() {
            parent.hit_points = child.hit_points;
        }
        // An explicit child `Scale = 1.0` must reset a parent's non-default
        // asset scale.  Comparing only the numeric value loses C++ INI
        // provenance for ChildObject/ObjectReskin inheritance.
        if child.scale_was_specified {
            parent.scale = child.scale;
            parent.scale_was_specified = true;
        }
        if child.owner.is_some() {
            parent.owner = child.owner;
        }
        if child.primary_weapon.is_some() {
            parent.primary_weapon = child.primary_weapon;
        }
        if child.secondary_weapon.is_some() {
            parent.secondary_weapon = child.secondary_weapon;
        }
        if child.tertiary_weapon.is_some() {
            parent.tertiary_weapon = child.tertiary_weapon;
        }

        // C++ ThingTemplate::parseWeaponTemplateSet clears every inherited
        // WeaponSet on the first child-authored WeaponSet
        // (`m_weaponsCopiedFromDefault`).  Retain the child's complete source
        // order rather than hybrid-merging condition rows: an omitted mine
        // row in a ChildObject must not leak through from its parent.
        if !child.weapon_sets.is_empty() {
            parent.weapon_sets = child.weapon_sets;
        }
        if !child.armor_sets.is_empty() {
            parent.armor_sets = child.armor_sets;
        }
        if child.subdual_damage_cap.is_some() {
            parent.subdual_damage_cap = child.subdual_damage_cap;
        }
        if child.subdual_heal_rate_frames.is_some() {
            parent.subdual_heal_rate_frames = child.subdual_heal_rate_frames;
        }
        if child.subdual_heal_amount.is_some() {
            parent.subdual_heal_amount = child.subdual_heal_amount;
        }

        // A ChildObject/ObjectReskin overrides the parent set it names, but
        // every row authored by the child stays in source order.  In
        // particular, a custom child with duplicate SET_NORMAL declarations
        // remains visibly ambiguous to RiderChangeContain rather than being
        // collapsed to the final declaration by the old compatibility map.
        if !child.locomotor_sets.is_empty() {
            parent.locomotor_sets.retain(|parent_set| {
                !child.locomotor_sets.iter().any(|child_set| {
                    child_set
                        .set_name
                        .eq_ignore_ascii_case(&parent_set.set_name)
                })
            });
            parent.locomotor_sets.extend(child.locomotor_sets);
        }

        for (slot, texture) in child.textures {
            parent.textures.insert(slot, texture);
        }
        for (key, value) in child.attributes {
            parent.attributes.insert(key, value);
        }

        parent.resolve_client_modules(&inherited_client_modules, initial_context);
        if parent.source_declarations.is_some() {
            parent.draw_modules = Self::resolved_draw_module_bodies(
                &parent.client_modules,
                &inherited_draw_modules,
                &authored_draw_modules,
            );
        }
        parent
    }

    fn is_default_thing_template_name(name: &str) -> bool {
        name.eq_ignore_ascii_case("DefaultThingTemplate")
    }

    fn is_default_object_ini(path: &str) -> bool {
        path.replace('\\', "/")
            .eq_ignore_ascii_case("Data/INI/Default/Object.ini")
    }

    /// Copy DefaultThingTemplate scalars/collections the way C++
    /// `ThingFactory::newTemplate` does (`*newTemplate = *defaultT`).
    ///
    /// A declared Draw follows the existing replacement policy. Without one,
    /// the default Draw and its model remain the effective source definition,
    /// matching the copied template before any Object-local fields are parsed.
    pub(crate) fn merge_default_thing_template(
        default: ObjectDefinition,
        mut child: ObjectDefinition,
    ) -> ObjectDefinition {
        child.source_declarations =
            ObjectDefinition::inherited_source_declarations(&default, &child);
        child.resolve_client_modules(&default.client_modules, default.client_module_parse_context);
        if child.source_declarations.is_some() {
            child.draw_modules = Self::resolved_draw_module_bodies(
                &child.client_modules,
                &default.draw_modules,
                &child.draw_modules,
            );
        }
        if child.source_declarations.is_none()
            && child.draw_modules.is_empty()
            && child.draw_module.is_none()
        {
            child.draw_modules = default.draw_modules.clone();
            child.draw_module = default.draw_module.clone();
            if child.model_name.is_none() {
                child.model_name = default.model_name.clone();
            }
        }

        if child.draw_module.is_none() {
            child.draw_module = child
                .draw_modules
                .first()
                .map(|module| module.declaration.clone());
            if child.model_name.is_none() && !child.draw_modules.is_empty() {
                child.model_name = default.model_name.clone();
            }
        }
        // ThingFactory.cpp copies DefaultThingTemplate wholesale before the
        // Object body is parsed. Behavior rows therefore begin with the
        // default rows, but each child module can clear a copied row whose
        // registered interface mask overlaps it (ThingTemplate.cpp:382-455).
        let copied_behavior_facts = default.copied_default_behavior_facts();
        if !default.behavior_modules.is_empty() {
            let child_behavior_operations = child.behavior_operations_for_clearing();
            let surviving_copied = ObjectDefinition::surviving_copied_default_behavior_modules(
                &default.behavior_modules,
                &copied_behavior_facts,
                child_behavior_operations.as_ref(),
                default.client_module_parse_context,
            );
            let mut behavior_modules = default
                .behavior_modules
                .iter()
                .filter(|module| {
                    module.module_tag.is_none()
                        || module.module_tag.as_deref().is_some_and(|tag| {
                            surviving_copied
                                .iter()
                                .any(|copied| copied.module_tag.eq_ignore_ascii_case(tag))
                        })
                })
                .cloned()
                .collect::<Vec<_>>();
            behavior_modules.extend(child.behavior_modules);
            child.behavior_modules = behavior_modules;
            child.copied_default_behavior_modules = surviving_copied;
        }

        child.attributes = Self::overlay_ini_attributes(default.attributes, child.attributes);

        if child.weapon_sets.is_empty() {
            child.weapon_sets = default.weapon_sets;
            if child.primary_weapon.is_none() {
                child.primary_weapon = default.primary_weapon;
            }
            if child.secondary_weapon.is_none() {
                child.secondary_weapon = default.secondary_weapon;
            }
            if child.tertiary_weapon.is_none() {
                child.tertiary_weapon = default.tertiary_weapon;
            }
        }
        if child.armor_sets.is_empty() {
            child.armor_sets = default.armor_sets;
            if child.armor_type.is_none() {
                child.armor_type = default.armor_type;
            }
        }
        if child.hit_points.is_none() {
            child.hit_points = default.hit_points;
        }
        if !child.scale_was_specified {
            child.scale = default.scale;
            child.scale_was_specified = default.scale_was_specified;
        }
        if child.owner.is_none() {
            child.owner = default.owner;
        }
        if child.subdual_damage_cap.is_none() {
            child.subdual_damage_cap = default.subdual_damage_cap;
        }
        if child.subdual_heal_rate_frames.is_none() {
            child.subdual_heal_rate_frames = default.subdual_heal_rate_frames;
        }
        if child.subdual_heal_amount.is_none() {
            child.subdual_heal_amount = default.subdual_heal_amount;
        }
        if child.locomotor_sets.is_empty() {
            child.locomotor_sets = default.locomotor_sets;
        }
        child
    }

    /// Project only the Draw bodies selected by the existing original-policy
    /// resolver. A copied Inheritable/like-kind survivor is not an all-parent
    /// append; removals and replacements already determined the exact order.
    fn resolved_draw_module_bodies(
        resolved: &[crate::assets::ClientModuleDeclaration],
        inherited: &[crate::assets::DrawModuleDefinition],
        authored: &[crate::assets::DrawModuleDefinition],
    ) -> Vec<crate::assets::DrawModuleDefinition> {
        resolved
            .iter()
            .filter(|entry| entry.kind == crate::assets::ClientModuleKind::Draw)
            .filter_map(|entry| {
                // A replacement reusing a tag selects its authored body.
                authored
                    .iter()
                    .chain(inherited.iter())
                    .find(|body| {
                        let mut tokens = body.declaration.split_whitespace();
                        tokens.next() == Some(entry.class_name.as_str())
                            && tokens.next() == entry.module_tag.as_deref()
                    })
                    .cloned()
            })
            .collect()
    }

    fn overlay_ini_attributes(
        mut base: HashMap<String, String>,
        overlay: HashMap<String, String>,
    ) -> HashMap<String, String> {
        for (key, value) in overlay {
            if let Some(existing) = base
                .keys()
                .find(|existing| existing.eq_ignore_ascii_case(&key))
                .cloned()
            {
                base.remove(&existing);
            }
            base.insert(key, value);
        }
        base
    }

    fn discover_object_ini_files(archive_system: &ArchiveFileSystem) -> Vec<String> {
        Self::select_catalogue_object_ini_files(archive_system.list_all_files())
    }

    /// C++ `GameEngine.cpp:458` loads `Data\\INI\\Default\\Object.ini` first,
    /// then `Data\\INI\\Object`. Live catalogue also keeps `crate.ini`.
    fn select_catalogue_object_ini_files<I, S>(paths: I) -> Vec<String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut default_object_ini = None;
        let mut discovered: Vec<String> = paths
            .into_iter()
            .map(|path| path.as_ref().replace('\\', "/"))
            .filter(|path| {
                if Self::is_default_object_ini(path) {
                    if default_object_ini.is_none() {
                        default_object_ini = Some(path.clone());
                    }
                    return false;
                }
                let normalized = path.to_ascii_lowercase();
                (normalized.starts_with("data/ini/object/") && normalized.ends_with(".ini"))
                    || normalized == "data/ini/crate.ini"
            })
            .collect();

        discovered.sort_by_key(|path| path.to_ascii_lowercase());
        discovered.dedup_by(|a, b| a.eq_ignore_ascii_case(b));

        discovered.insert(
            0,
            default_object_ini.unwrap_or_else(|| "Data/INI/Default/Object.ini".to_string()),
        );
        discovered
    }

    /// Get the texture filename for an object
    /// Matches C++ WW3DAssetManager::Get_Texture() behavior
    pub fn get_texture_for_object(&self, object_name: &str) -> Option<String> {
        self.get_texture_for_object_with_model(object_name, None)
    }

    /// Get the model filename for an object
    pub fn get_model_for_object(&self, object_name: &str) -> Option<String> {
        self.catalog.model_name_for_object(object_name).map(str::to_owned)
    }

    /// Select an exact source-authored model for the supplied C++
    /// ModelConditionFlags bit bank.  `None` means this Object identity is not
    /// present in the loaded catalogue; callers may then keep their separately
    /// authored template model, but must never synthesize a suffix variant.
    pub fn select_model_for_object_conditions(
        &self,
        object_name: &str,
        condition_bits: u128,
    ) -> Option<AuthoredConditionModelSelection> {
        self.resolve_object_definition(object_name, None)
            .map(|definition| definition.select_primary_model_for_conditions(condition_bits))
    }

    /// Select all exact W3D models contributed by source-authored Draw modules.
    ///
    /// `None` means the Object has no retained selectable Draw state (or is
    /// absent from the catalogue), so callers may keep an independent template
    /// model. `Some(vec![])` instead means source state exists but no module is
    /// safely drawable for this condition bank; callers must fail closed.
    pub fn select_draw_models_for_object_conditions(
        &self,
        object_name: &str,
        condition_bits: u128,
    ) -> Option<Vec<AuthoredDrawModel>> {
        self.catalog
            .select_draw_models_for_object_conditions(object_name, condition_bits)
    }

    /// Get the full object definition
    pub fn get_object_definition(&self, object_name: &str) -> Option<&ObjectDefinition> {
        self.catalog.object_definitions.get(object_name)
    }

    /// Resolve an object definition by its authored Object INI identity.
    ///
    /// `model_hint` is retained at this boundary for callers that carry W3D
    /// context, but it is deliberately not an identity fallback.  A single
    /// W3D basename can be used by distinct faction, condition-state, or
    /// reskin definitions; choosing the first matching definition would
    /// borrow the wrong texture/state rather than reproduce C++ rendering.
    pub fn resolve_object_definition(
        &self,
        object_name: &str,
        _model_hint: Option<&str>,
    ) -> Option<&ObjectDefinition> {
        self.catalog.resolve(object_name)
    }

    pub(super) fn object_catalog(&self) -> Arc<ObjectCatalog> {
        Arc::clone(&self.catalog)
    }

    /// Get all loaded object definitions
    pub fn get_all_objects(&self) -> &HashMap<String, ObjectDefinition> {
        &self.catalog.object_definitions
    }

    /// Take a stable, owned view of the resolved retail Object INI catalogue.
    ///
    /// Callers which seed gameplay templates must not retain a borrow through
    /// the asset-manager mutex.  Sorting also makes a complete seed
    /// deterministic, which matters for reproducible offline saves and
    /// diagnostics.
    pub fn object_definitions_snapshot(&self) -> Vec<(String, ObjectDefinition)> {
        let mut definitions: Vec<_> = self
            .catalog
            .object_definitions
            .iter()
            .map(|(name, definition)| (name.clone(), definition.clone()))
            .collect();
        definitions.sort_unstable_by(|(left, _), (right, _)| left.cmp(right));
        definitions
    }

    /// Overlay leftover map.ini Object CREATE_OVERRIDES onto the live catalog.
    pub fn overlay_object_create_overrides(
        &mut self,
        name: &str,
        reskin_from: &str,
        properties: &HashMap<String, String>,
    ) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let lookup_key = Self::normalize_object_key(name);
        let canonical = self
            .catalog
            .normalized_name_lookup
            .get(&lookup_key)
            .cloned()
            .unwrap_or_else(|| name.to_string());
        let mut definition =
            if let Some(existing) = self.catalog.object_definitions.get(&canonical).cloned() {
                existing
            } else if !reskin_from.is_empty() {
                if let Some(parent) = self.resolve_object_definition(reskin_from, None).cloned() {
                    let mut child = parent;
                    child.name = name.to_string();
                    child.parent_name = Some(reskin_from.to_string());
                    child
                } else {
                    let mut child = ObjectDefinition::new(name.to_string());
                    child.parent_name = Some(reskin_from.to_string());
                    child
                }
            } else {
                ObjectDefinition::new(name.to_string())
            };
        definition.apply_create_override_properties(properties);
        // A map overlay is this game's: copy the shared catalogue on write.
        let catalog = self.catalog_mut();
        catalog.register_definition_indices(&definition.name);
        if let Some(model) = definition.model_name.as_deref() {
            catalog
                .model_cache
                .insert(definition.name.clone(), model.to_string());
        }
        if let Some(texture) = definition.get_primary_texture() {
            catalog
                .texture_cache
                .insert(definition.name.clone(), texture.to_string());
        }
        catalog
            .object_definitions
            .insert(definition.name.clone(), definition);
    }

    /// Admit one already-resolved Object definition to this manager's own
    /// catalogue for focused host tests. Production content still enters only
    /// through archive initialization or a map CREATE override.
    #[cfg(test)]
    pub(crate) fn admit_test_object_definition(&mut self, definition: ObjectDefinition) {
        let catalog = self.catalog_mut();
        catalog.register_definition_indices(&definition.name);
        if let Some(model) = definition.model_name.as_deref() {
            catalog
                .model_cache
                .insert(definition.name.clone(), model.to_string());
        }
        if let Some(texture) = definition.get_primary_texture() {
            catalog
                .texture_cache
                .insert(definition.name.clone(), texture.to_string());
        }
        catalog
            .object_definitions
            .insert(definition.name.clone(), definition);
    }

    /// Check if an object is defined
    pub fn has_object(&self, object_name: &str) -> bool {
        self.resolve_object_definition(object_name, None).is_some()
    }

    /// Get total number of objects loaded
    pub fn object_count(&self) -> usize {
        self.catalog.object_definitions.len()
    }

    /// Check if manager is initialized
    pub fn is_initialized(&self) -> bool {
        self.initialized
    }

    /// Get all texture filenames that should be preloaded
    /// Returns a Vec of unique texture filenames defined in INI object definitions
    pub fn get_all_texture_filenames(&self) -> Vec<String> {
        let mut textures = std::collections::HashSet::new();

        // Collect all texture filenames from all object definitions
        for (_, def) in self.catalog.object_definitions.iter() {
            if let Some(texture) = def.get_primary_texture() {
                textures.insert(texture.to_string());
            }
        }

        // Convert to Vec and sort for consistent ordering
        let mut texture_vec: Vec<String> = textures.into_iter().collect();
        texture_vec.sort();
        texture_vec
    }
}

impl Default for WW3DAssetManager {
    fn default() -> Self {
        Self::new()
    }
}

impl WW3DAssetManager {
    /// This manager's own catalogue, copied out of the shared one first.
    fn catalog_mut(&mut self) -> &mut ObjectCatalog {
        Arc::make_mut(&mut self.catalog)
    }

    #[cfg(test)]
    fn register_definition_indices(&mut self, name: &str, _def: &ObjectDefinition) {
        self.catalog_mut().register_definition_indices(name);
    }

    fn get_texture_for_object_with_model(
        &self,
        object_name: &str,
        model_hint: Option<&str>,
    ) -> Option<String> {
        if let Some(texture) = self.catalog.texture_cache.get(object_name) {
            return Some(texture.clone());
        }

        if let Some(def) = self.resolve_object_definition(object_name, model_hint) {
            if let Some(texture) = def.get_primary_texture() {
                return Some(texture.to_string());
            }
        }

        None
    }

    #[inline]
    fn normalize_object_key(name: &str) -> String {
        name.trim().to_ascii_lowercase()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_asset_manager_creation() {
        let manager = WW3DAssetManager::new();
        assert!(!manager.is_initialized());
        assert_eq!(manager.object_count(), 0);
    }

    #[test]
    fn test_texture_lookup() {
        let mut manager = WW3DAssetManager::new();

        // Manually add a test definition
        let mut def = ObjectDefinition::new("TestUnit".to_string());
        def.textures
            .insert("0".to_string(), "test_texture.tga".to_string());
        manager
            .catalog_mut()
            .object_definitions
            .insert("TestUnit".to_string(), def);
        manager
            .catalog_mut()
            .texture_cache
            .insert("TestUnit".to_string(), "test_texture.tga".to_string());

        let texture = manager.get_texture_for_object("TestUnit");
        assert_eq!(texture, Some("test_texture.tga".to_string()));
    }

    #[test]
    fn model_hint_does_not_substitute_a_different_object_definition() {
        let mut manager = WW3DAssetManager::new();
        let mut def = ObjectDefinition::new("AmericaVehicleHumvee".to_string());
        def.model_name = Some("AVHUMMER".to_string());
        def.textures
            .insert("0".to_string(), "avhummer.tga".to_string());

        manager
            .catalog_mut()
            .object_definitions
            .insert("AmericaVehicleHumvee".to_string(), def.clone());
        manager.register_definition_indices("AmericaVehicleHumvee", &def);

        assert_eq!(
            manager.get_texture_for_object_with_model("NotInDefinitions", Some("avhummer")),
            None
        );
    }

    #[test]
    fn object_definition_snapshot_is_owned_and_name_sorted() {
        let mut manager = WW3DAssetManager::new();
        manager.catalog_mut().object_definitions.insert(
            "ZuluUnit".to_string(),
            ObjectDefinition::new("ZuluUnit".to_string()),
        );
        manager.catalog_mut().object_definitions.insert(
            "AlphaUnit".to_string(),
            ObjectDefinition::new("AlphaUnit".to_string()),
        );

        let mut snapshot = manager.object_definitions_snapshot();
        assert_eq!(
            snapshot
                .iter()
                .map(|(name, _)| name.as_str())
                .collect::<Vec<_>>(),
            ["AlphaUnit", "ZuluUnit"]
        );
        snapshot[0].1.display_name = "owned copy".to_string();
        assert!(
            manager
                .get_object_definition("AlphaUnit")
                .is_some_and(|definition| definition.display_name.is_empty())
        );
    }

    #[test]
    fn explicit_child_scale_one_resets_inherited_asset_scale() {
        let mut parent = ObjectDefinition::new("ScaledParent".to_string());
        parent.scale = 0.66;
        parent.scale_was_specified = true;

        let mut child = ObjectDefinition::new("ResetChild".to_string());
        child.parent_name = Some("ScaledParent".to_string());
        child.scale = 1.0;
        child.scale_was_specified = true;

        let resolved = WW3DAssetManager::merge_definition_inheritance(parent, child);
        assert_eq!(resolved.scale, 1.0);
        assert!(resolved.scale_was_specified);
    }

    #[test]
    fn inherited_draw_state_table_survives_child_and_reskin_resolution() {
        let source = r#"
Object BaseConditionUnit
  Draw = W3DModelDraw ModuleTag_01
    DefaultConditionState
      Model = BaseModel
    End
    ConditionState = DAMAGED
      Model = BaseModelDamaged
    End
  End
End

ChildObject PlainChild BaseConditionUnit
  DisplayName = INHERITS_DRAW_DATA
End

ObjectReskin ReskinnedChild BaseConditionUnit
  Draw = W3DModelDraw ModuleTag_01
    DefaultConditionState
      Model = ReskinModel
    End
  End
End
"#;
        let mut parser = IniParser::new();
        parser
            .parse_ini_content(source, "draw_inheritance.ini")
            .expect("parse source definitions");
        let base = parser
            .get_definition("BaseConditionUnit")
            .expect("base")
            .clone();
        let plain_child = parser
            .get_definition("PlainChild")
            .expect("plain child")
            .clone();
        let reskin_child = parser
            .get_definition("ReskinnedChild")
            .expect("reskin child")
            .clone();

        let inherited = WW3DAssetManager::merge_definition_inheritance(base.clone(), plain_child);
        assert_eq!(
            inherited.select_primary_model_for_conditions(0),
            AuthoredConditionModelSelection::Model("BaseModel".to_string()),
            "a child without Draw must retain its parent's source state table"
        );

        let reskinned = WW3DAssetManager::merge_definition_inheritance(base, reskin_child);
        assert_eq!(
            reskinned.select_primary_model_for_conditions(0),
            AuthoredConditionModelSelection::Model("ReskinModel".to_string()),
            "a reskin Draw table replaces rather than hybrid-merges the parent table"
        );
    }

    #[test]
    fn child_weapon_set_replaces_parent_collection_without_leaking_mine_detail() {
        let source = r#"
Object ParentMineClearer
  WeaponSet
    Conditions = None
    Weapon = PRIMARY ParentGun
  End
  WeaponSet
    Conditions = MINE_CLEARING_DETAIL
    Weapon = PRIMARY DozerMineDisarmingWeapon
  End
End

ChildObject ChildWithoutMineDetail ParentMineClearer
  WeaponSet
    Conditions = None
    Weapon = PRIMARY ChildGun
  End
End
"#;
        let mut parser = IniParser::new();
        parser
            .parse_ini_content(source, "weapon_set_inheritance.ini")
            .expect("parse parent and child WeaponSets");
        let parent = parser
            .get_definition("ParentMineClearer")
            .expect("parent")
            .clone();
        let child = parser
            .get_definition("ChildWithoutMineDetail")
            .expect("child")
            .clone();

        let resolved = WW3DAssetManager::merge_definition_inheritance(parent, child);
        assert_eq!(resolved.weapon_sets.len(), 1);
        assert_eq!(resolved.base_weapon_name(0), Some("ChildGun"));
        assert_eq!(
            resolved.mine_clearing_primary_weapon_name(),
            None,
            "C++ clears every copied WeaponSet on the child's first authored row"
        );
    }

    #[test]
    fn child_behavior_tags_replace_temporary_weapon_modules_in_place() {
        let source = r#"
Object ParentTemporaryWeaponProbe
  Behavior = FireWeaponWhenDamagedBehavior ModuleTag_TemporaryDamage
    ReactionWeaponDamaged = ParentReactionWeapon
  End
  Behavior = FireWeaponWhenDeadBehavior ModuleTag_TemporaryDeath
    DeathWeapon = ParentDeathWeapon
  End
End

ChildObject ChildTemporaryWeaponProbe ParentTemporaryWeaponProbe
  Behavior = FireWeaponWhenDamagedBehavior moduletag_temporarydamage
    ReactionWeaponDamaged = ChildReactionWeapon
    ContinuousWeaponRubble = ChildContinuousWeapon
  End
  Behavior = FireWeaponWhenDeadBehavior ModuleTag_AdditionalDeath
    DeathWeapon = ChildAdditionalDeathWeapon
  End
End
"#;
        let mut parser = IniParser::new();
        parser
            .parse_ini_content(source, "temporary_weapon_inheritance.ini")
            .expect("parse temporary weapon source");
        let parent = parser
            .get_definition("ParentTemporaryWeaponProbe")
            .expect("parent")
            .clone();
        let child = parser
            .get_definition("ChildTemporaryWeaponProbe")
            .expect("child")
            .clone();

        let resolved = WW3DAssetManager::merge_definition_inheritance(parent, child);
        assert_eq!(resolved.behavior_modules.len(), 3);
        assert_eq!(
            resolved.behavior_modules[0].module_tag.as_deref(),
            Some("moduletag_temporarydamage"),
            "case-insensitive tag identity replaces the parent module at its original index"
        );
        assert_eq!(
            resolved.behavior_modules[0].attribute("ReactionWeaponDamaged"),
            Some("ChildReactionWeapon")
        );
        assert_eq!(
            resolved.behavior_modules[1].attribute("DeathWeapon"),
            Some("ParentDeathWeapon"),
            "unmentioned tagged parent behavior remains source-position stable"
        );
        assert_eq!(
            resolved.behavior_modules[2].attribute("DeathWeapon"),
            Some("ChildAdditionalDeathWeapon"),
            "a new tag appends after inherited modules"
        );
    }

    #[test]
    fn catalogue_discovery_loads_default_object_ini_first() {
        let discovered = WW3DAssetManager::select_catalogue_object_ini_files([
            "Data/INI/Object/America.ini",
            "Data/INI/Crate.ini",
            r"Data\INI\Default\Object.ini",
            "Data/INI/Object/China.ini",
            "Data/INI/Weapon.ini",
        ]);
        assert_eq!(
            discovered[0].replace('\\', "/").to_ascii_lowercase(),
            "data/ini/default/object.ini"
        );
        assert!(
            discovered
                .iter()
                .any(|path| path.eq_ignore_ascii_case("Data/INI/Crate.ini"))
        );
        assert!(
            discovered
                .iter()
                .any(|path| path.eq_ignore_ascii_case("Data/INI/Object/America.ini"))
        );
        assert!(
            !discovered
                .iter()
                .any(|path| path.to_ascii_lowercase().contains("weapon.ini"))
        );
    }

    #[test]
    fn catalogue_discovery_requests_default_object_ini_even_when_unlistable() {
        let discovered =
            WW3DAssetManager::select_catalogue_object_ini_files(["Data/INI/Object/America.ini"]);
        assert_eq!(discovered[0], "Data/INI/Default/Object.ini");
    }

    #[test]
    fn default_destroy_die_survives_until_die_interface_overlap() {
        let source = r#"
Object DefaultThingTemplate
  VisionRange = 0.0
  Geometry = SPHERE
  GeometryMajorRadius = 1.0
  GeometryIsSmall = Yes
  Scale = 1.0
  Shadow = NONE
  TransportSlotCount = 0
  EnergyProduction = 0
  WeaponSet
    Conditions = None
    Weapon = PRIMARY None
    Weapon = SECONDARY None
    Weapon = TERTIARY None
  End
  ArmorSet
    Conditions = None
    Armor = NoArmor
    DamageFX = None
  End
  Behavior = DestroyDie ModuleTag_DefaultDestroyDie
  End
End

Object BareUnit
  DisplayName = BARE
  VisionRange = 150.0
End

Object UnauthoredUnit
  DisplayName = UNAUTHORED
End

Object NonDieUnit
  Behavior = PhysicsBehavior ModuleTag_Physics
  End
End

Object DieUnit
  Behavior = KeepObjectDie ModuleTag_KeepObject
  End
End

ChildObject ChildBareUnit BareUnit
End

ChildObject ChildDieUnit ChildBareUnit
  Behavior = KeepObjectDie ModuleTag_ChildKeepObject
  End
End
"#;
        let mut parser = IniParser::new();
        parser
            .parse_ini_content(source, "default_thing_template.ini")
            .expect("parse default + objects");
        let raw: HashMap<String, ObjectDefinition> = parser
            .get_all_definitions()
            .iter()
            .map(|(name, definition)| (name.clone(), definition.clone()))
            .collect();
        let default_name = raw
            .keys()
            .find(|key| WW3DAssetManager::is_default_thing_template_name(key))
            .cloned();
        let mut resolved = HashMap::new();
        let mut stack = HashSet::new();
        let mut resolve = |name| {
            WW3DAssetManager::resolve_inherited_definition_with_default(
                name,
                &raw,
                &mut resolved,
                &mut stack,
                default_name.as_deref(),
            )
            .unwrap_or_else(|| panic!("missing {name}"))
        };
        let bare = resolve("BareUnit");
        let unauthored = resolve("UnauthoredUnit");
        let non_die = resolve("NonDieUnit");
        let die = resolve("DieUnit");
        let child_bare = resolve("ChildBareUnit");
        let child_die = resolve("ChildDieUnit");

        fn attr<'a>(definition: &'a ObjectDefinition, key: &str) -> Option<&'a str> {
            definition
                .attributes
                .iter()
                .find_map(|(name, value)| name.eq_ignore_ascii_case(key).then(|| value.as_str()))
        }
        fn classes(definition: &ObjectDefinition) -> Vec<&str> {
            definition
                .behavior_modules
                .iter()
                .map(|module| module.class_name.as_str())
                .collect()
        }

        assert_eq!(attr(&bare, "visionrange"), Some("150.0"));
        assert_eq!(attr(&bare, "geometry"), Some("SPHERE"));
        assert_eq!(attr(&bare, "geometryissmall"), Some("Yes"));
        assert_eq!(attr(&unauthored, "visionrange"), Some("0.0"));
        assert_eq!(attr(&unauthored, "shadow"), Some("NONE"));
        assert_eq!(attr(&unauthored, "transportslotcount"), Some("0"));
        assert_eq!(attr(&unauthored, "energyproduction"), Some("0"));
        assert_eq!(unauthored.weapon_sets.len(), 1);
        assert_eq!(unauthored.base_weapon_name(0), None);
        assert_eq!(unauthored.armor_sets.len(), 1);
        assert_eq!(classes(&bare), ["DestroyDie"]);
        assert_eq!(classes(&unauthored), ["DestroyDie"]);
        assert_eq!(classes(&non_die), ["DestroyDie", "PhysicsBehavior"]);
        assert_eq!(classes(&die), ["KeepObjectDie"]);
        assert!(
            unauthored
                .copied_default_behavior_modules
                .iter()
                .any(|copied| copied.module_tag == "ModuleTag_DefaultDestroyDie")
        );
        assert_eq!(classes(&child_bare), ["DestroyDie"]);
        assert_eq!(classes(&child_die), ["KeepObjectDie"]);
        assert!(child_die.copied_default_behavior_modules.is_empty());
        assert!(die.copied_default_behavior_modules.is_empty());
    }

    #[test]
    fn default_behavior_copy_preserves_cpp_wrapper_policy() {
        let source = r#"
Object DefaultThingTemplate
  KindOf = NONE
  IsTrainable = No
  Body = InactiveBody ModuleTag_DefaultInactiveBody
  End
  Behavior = DestroyDie ModuleTag_DefaultDestroyDie
  End
  InheritableModule
    Behavior = AutoHealBehavior ModuleTag_DefaultAutoHealBehavior
    End
  End
  OverrideableByLikeKind
    Behavior = StealthUpdate ModuleTag_DefaultStealthUpdate
    End
  End
End

Object BareCopy
End

Object BodyOnly
  Body = ActiveBody ModuleTag_ActiveBody
  End
End

Object StructureUpdate
  KindOf = STRUCTURE
  Behavior = LifetimeUpdate ModuleTag_Lifetime
  End
End

Object VehicleUpdate
  KindOf = VEHICLE
  IsTrainable = Yes
  Behavior = LifetimeUpdate ModuleTag_Lifetime
  End
End

Object VehicleLateTrainable
  KindOf = VEHICLE
  Behavior = LifetimeUpdate ModuleTag_Lifetime
  End
  IsTrainable = Yes
End
"#;
        let mut parser = IniParser::new();
        parser.parse_ini_content(source, "default-behavior-policy.ini").unwrap();
        let raw: HashMap<String, ObjectDefinition> = parser
            .get_all_definitions()
            .iter()
            .map(|(name, definition)| (name.clone(), definition.clone()))
            .collect();
        let mut resolved = HashMap::new();
        let mut stack = HashSet::new();
        let mut resolve = |name| {
            WW3DAssetManager::resolve_inherited_definition_with_default(
                name,
                &raw,
                &mut resolved,
                &mut stack,
                Some("DefaultThingTemplate"),
            )
            .unwrap_or_else(|| panic!("missing {name}"))
        };
        fn classes(definition: &ObjectDefinition) -> Vec<&str> {
            definition
                .behavior_modules
                .iter()
                .map(|module| module.class_name.as_str())
                .collect()
        }
        let bare_copy = resolve("BareCopy");
        let body_only = resolve("BodyOnly");
        let structure_update = resolve("StructureUpdate");
        let vehicle_update = resolve("VehicleUpdate");
        let vehicle_late_trainable = resolve("VehicleLateTrainable");
        assert_eq!(
            classes(&bare_copy),
            [
                "InactiveBody",
                "DestroyDie",
                "AutoHealBehavior",
                "StealthUpdate"
            ]
        );
        assert_eq!(
            classes(&body_only),
            [
                "DestroyDie",
                "AutoHealBehavior",
                "StealthUpdate",
                "ActiveBody"
            ]
        );
        assert_eq!(
            classes(&structure_update),
            ["InactiveBody", "DestroyDie", "LifetimeUpdate"]
        );
        assert_eq!(
            classes(&vehicle_update),
            [
                "InactiveBody",
                "DestroyDie",
                "AutoHealBehavior",
                "StealthUpdate",
                "LifetimeUpdate"
            ]
        );
        assert_eq!(
            classes(&vehicle_late_trainable),
            [
                "InactiveBody",
                "DestroyDie",
                "StealthUpdate",
                "LifetimeUpdate"
            ]
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn parallel_equivalence_fixture(object_count: usize) -> String {
        use std::fmt::Write as _;
        let mut source = String::from("; synthetic parallel-object fixture\n");
        for index in 0..object_count {
            let final_duplicate = index + 1 == object_count;
            let name = if index == 0 || final_duplicate {
                "DuplicateUnit".to_string()
            } else {
                format!("ParallelUnit{index}")
            };
            if index % 11 == 10 && !final_duplicate {
                writeln!(source, "ChildObject {name} DuplicateUnit").unwrap();
            } else if index % 13 == 12 && !final_duplicate {
                writeln!(source, "ObjectReskin {name} DuplicateUnit").unwrap();
            } else {
                writeln!(source, "Object {name}").unwrap();
            }
            let display = if final_duplicate {
                "OBJECT:DuplicateLast".to_string()
            } else {
                format!("OBJECT:Unit{index}")
            };
            writeln!(
                source,
                "  DisplayName = {display}\n  Draw = W3DModelDraw ModuleTag_01\n    DefaultConditionState\n      Model = Model{index}\n      AnimationSpeedFactorRange 0.9 1.1\n      WaitForStateToFinishIfPossible TRANS_STAND\n    End\n    ConditionState = DAMAGED\n      Model = Model{index}_D\n    End\n  End\n  Behavior = DeployStyleMeleeAttackBehavior ModuleTag_02\n    Turret\n      TurretTurnRate = 90\n    End\n    PackTime = 1000\n  End\n  WeaponSet\n    Conditions = None\n    Weapon = PRIMARY ParallelGun\n  End\n  ArmorSet\n    Conditions = None\n    Armor = NoArmor\n  End\n  Prerequisites\n    Object = DuplicateUnit\n  End\n  UnitSpecificSounds\n    VoiceSelect = ParallelVoice\n  End\n  Locomotor = SET_NORMAL ParallelLocomotor\nEnd\n; inter-object comment\n"
            )
            .unwrap();
        }
        source
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn object_ini_scanner_tracks_nested_blocks_and_no_equals_scalars() {
        let source = "; prologue\nObject Alpha\n  Draw = W3DModelDraw Tag\n    DefaultConditionState\n      Model = Alpha\n      AnimationSpeedFactorRange 0.9 1.1\n    End\n    ConditionState = DAMAGED\n      Model = Alpha_D\n    End\n  End\n  Behavior = DeployStyleMeleeAttackBehavior Tag\n    Turret\n      TurretTurnRate = 90\n    End\n  End\nEnd\n; between\nChildObject Beta Alpha\nEnd\n";
        let blocks = scan_object_ini_block_extents(source).expect("clean object stream");
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].start_line, 0, "first segment extends to file start");
        assert!(
            source[blocks[0].start_byte..blocks[0].end_byte].starts_with(
                "; prologue\nObject Alpha\n  Draw = W3DModelDraw Tag\n    DefaultConditionState\n      Model = Alpha\n      AnimationSpeedFactorRange 0.9 1.1\n    End\n    ConditionState = DAMAGED\n      Model = Alpha_D\n    End\n  End\n  Behavior = DeployStyleMeleeAttackBehavior Tag\n    Turret\n      TurretTurnRate = 90\n    End\n  End\nEnd\n"
            ),
            "first segment keeps the whole object body plus trailing noise"
        );
        assert_eq!(blocks[1].start_line, 18);
        assert_eq!(blocks[0].end_byte, blocks[1].start_byte);
        assert_eq!(blocks[1].end_byte, source.len());

        // Retail AmericaVehicle.ini and BossGeneral.ini contain this stray
        // upgrade note on a nested module terminator.  It must not leave the
        // scanner's depth stuck inside the Behavior and force a serial fallback.
        let retail_stray = "Object Alpha\n  Behavior = ObjectCreationUpgrade Tag\n    ConflictsWith = Upgrade_Other\n  End Upgrade_AmericaHallfireDrone\n  Behavior = ProductionUpdate Tag2\n  End\nEnd\n";
        // A single object is never worth splitting; the scanner declines it
        // (None) and the whole-file path parses it exactly.  The regression
        // coverage for the stray nested End note lives in the multi-object
        // fixtures above, where the note must not corrupt depth tracking.
        assert!(scan_object_ini_block_extents(retail_stray).is_none());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn object_ini_scanner_rejects_unterminated_or_overlapping_objects() {
        // Unterminated: the final object never closes at depth 0.
        // Overlapping: the first object's depth-0 End only appears after the
        // next object header, so a chunk-bounded capture would diverge from
        // the serial forward scan.
        for source in [
            "Object Alpha\n  Draw = W3DModelDraw Tag\n    DefaultConditionState\n    End\n",
            "Object Alpha\n  Draw = W3DModelDraw Tag\n  End\nObject Beta\nEnd\nEnd\n",
        ] {
            assert!(
                scan_object_ini_block_extents(source).is_none(),
                "unterminated/overlapping stream must keep the serial path: {source:?}"
            );
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn object_ini_scanner_segments_cover_mixed_noise_contiguously() {
        // ObjectCreationList and other foreign blocks are noise to the object
        // parser: the flat state machine ignores them outside objects, so
        // segments span header-to-next-header including the noise, and tile
        // the exact file bytes contiguously.
        let source = "; preamble noise\nObjectCreationList Example\n  CreateObject\n    ObjectNames = X\n  End\nEnd\nObject Alpha\n  ArmorSet\n    Armor = NoArmor\n  End\nEnd\nCrateData Noise\n  CreationChance = 1.0\nEnd\nObject Beta Alpha\nEnd\n";
        let segments = scan_object_ini_block_extents(source).expect("mixed noise stream segments");
        assert_eq!(segments.len(), 2);
        assert_eq!(segments[0].start_byte, 0);
        assert_eq!(segments[0].start_line, 0);
        assert_eq!(segments[0].end_byte, segments[1].start_byte);
        assert_eq!(segments[1].end_byte, source.len());
        // The boundary lands exactly on the second object header line.
        let boundary = segments[1].start_byte;
        assert!(source[boundary..].starts_with("Object Beta Alpha"));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn parallel_object_ini_parse_matches_serial_merged_definitions() {
        let content = parallel_equivalence_fixture(240);
        assert!(
            content.len() >= OBJECT_INI_INTRA_FILE_PARALLEL_MIN_BYTES,
            "fixture must exercise the intra-file path"
        );
        let filename = "parallel-equivalence.ini".to_string();
        let sources = vec![(&filename, content.clone())];
        let units = object_ini_work_units(&sources);
        assert!(
            units.len() > 1,
            "fixture must produce multiple intra-file work units"
        );
        assert!(units.iter().any(|unit| unit.line_number_base > 0));

        let mut serial_parser = IniParser::new();
        let serial_count = serial_parser
            .parse_ini_content(&content, &filename)
            .expect("serial fixture parse");
        let serial_definitions = serial_parser.into_definitions();

        let results = WW3DAssetManager::parse_object_ini_sources(&sources);
        assert_eq!(results.len(), 1);
        let (parallel_parser, parallel_count, errors) = results.into_iter().next().unwrap();
        assert!(errors.is_empty(), "parallel fixture errors: {errors:?}");
        assert_eq!(parallel_count, serial_count);
        let parallel_definitions = parallel_parser.into_definitions();
        assert_eq!(parallel_definitions, serial_definitions);
        assert_eq!(
            parallel_definitions
                .get("DuplicateUnit")
                .map(|definition| definition.display_name.as_str()),
            Some("OBJECT:DuplicateLast"),
            "the later duplicate definition must remain last-wins in source order"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn parallel_object_ini_parse_preserves_first_error_and_partial_prefix() {
        let mut content = parallel_equivalence_fixture(240);
        content.push_str(
            "Object ErrorTail\n  Locomotor = SET_NORMAL FirstLocomotor\n  Locomotor = SET_NORMAL SecondLocomotor\nEnd\nObject UnreachableLater\nEnd\n",
        );
        let filename = "parallel-error.ini".to_string();
        let sources = vec![(&filename, content.clone())];
        assert!(
            object_ini_work_units(&sources).len() > 1,
            "fixture must exercise chunked parsing"
        );

        let mut serial_parser = IniParser::new();
        assert!(serial_parser.parse_ini_content(&content, &filename).is_err());
        let serial_definitions = serial_parser.into_definitions();

        let results = WW3DAssetManager::parse_object_ini_sources(&sources);
        assert_eq!(results.len(), 1);
        let (parallel_parser, parallel_count, errors) = results.into_iter().next().unwrap();
        assert_eq!(parallel_count, 0, "a file parse error keeps the legacy zero count");
        assert_eq!(errors.len(), 1, "only the first source-order error is reported");
        let parallel_definitions = parallel_parser.into_definitions();
        assert_eq!(parallel_definitions, serial_definitions);
        assert!(!parallel_definitions.contains_key("ErrorTail"));
        assert!(!parallel_definitions.contains_key("UnreachableLater"));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn parallel_results_keep_exact_file_order_for_cross_file_last_wins() {
        let first_name = "first-large.ini".to_string();
        let second_name = "second-small.ini".to_string();
        let first_content = parallel_equivalence_fixture(240);
        let second_content =
            "Object DuplicateUnit\n  DisplayName = OBJECT:SecondFileWins\nEnd\n".to_string();
        let sources = vec![
            (&first_name, first_content),
            (&second_name, second_content),
        ];
        assert!(
            object_ini_work_units(&sources)
                .iter()
                .any(|unit| unit.file_index == 0 && unit.chunk_index == 1),
            "the first source must be split while the second remains a later whole file"
        );

        let results = WW3DAssetManager::parse_object_ini_sources(&sources);
        assert_eq!(results.len(), 2);
        let mut merged = IniParser::new();
        for (parser, _, errors) in results {
            assert!(errors.is_empty(), "{errors:?}");
            merged.merge_definitions(parser.into_definitions());
        }
        assert_eq!(
            merged
                .get_definition("DuplicateUnit")
                .map(|definition| definition.display_name.as_str()),
            Some("OBJECT:SecondFileWins"),
            "result folding must retain the original file order before file-level merge"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn retail_faction_building_source() -> Option<(std::path::PathBuf, String)> {
        if let Ok(path) = std::env::var("GENERALS_OBJECT_INI_FILE") {
            let path = std::path::PathBuf::from(path);
            if let Ok(content) = std::fs::read_to_string(&path) {
                return Some((path, content));
            }
        }

        let mut roots = Vec::new();
        if let Ok(path) = std::env::var("GENERALS_ASSETS_DIR") {
            roots.push(std::path::PathBuf::from(path));
        }
        if let Ok(path) = std::env::var("GENERALS_INSTALL_PATH") {
            roots.push(std::path::PathBuf::from(path));
        }
        roots.extend(game_engine::common::system::install_layout::extracted_asset_roots());
        let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        roots.push(repo_root.join("windows_game/extracted_big_files/INIZH"));
        roots.push(repo_root.join("windows_game/extracted_big_files_v2/INIZH"));
        roots.push(repo_root.join("GeneralsRust/windows_game/extracted_big_files_v2/INI"));
        roots.push(repo_root.join("GeneralsRust/windows_game/extracted_big_files_v2/INIZH"));

        for root in roots {
            for candidate in [
                root.join("Data/INI/Object/FactionBuilding.ini"),
                root.join("INI/Object/FactionBuilding.ini"),
                root.join("Object/FactionBuilding.ini"),
                root.join("FactionBuilding.ini"),
            ] {
                if let Ok(content) = std::fs::read_to_string(&candidate) {
                    return Some((candidate, content));
                }
            }
        }
        None
    }

    /// Key equivalence proof on retail input when the host has the extracted
    /// game assets.  The synthetic test above is the always-on oracle; this
    /// environmental test additionally covers the exact large file shape that
    /// motivated intra-file parallelism.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn retail_faction_building_parallel_parse_matches_serial_when_available() {
        let Some((path, content)) = retail_faction_building_source() else {
            eprintln!(
                "retail FactionBuilding.ini not reachable; set GENERALS_OBJECT_INI_FILE to run this equivalence proof"
            );
            return;
        };
        let blocks = scan_object_ini_block_extents(&content).unwrap_or_else(|| {
            panic!("retail object INI should be a clean object stream: {}", path.display())
        });
        assert!(blocks.len() > 20);
        let filename = "Data/INI/Object/FactionBuilding.ini".to_string();
        let sources = vec![(&filename, content.clone())];
        assert!(
            object_ini_work_units(&sources).len() > 1,
            "retail FactionBuilding.ini must use intra-file parallelism"
        );

        let mut serial_parser = IniParser::new();
        let serial_count = serial_parser
            .parse_ini_content(&content, &filename)
            .expect("serial retail parse");
        let serial_definitions = serial_parser.into_definitions();

        let results = WW3DAssetManager::parse_object_ini_sources(&sources);
        assert_eq!(results.len(), 1);
        let (parallel_parser, parallel_count, errors) = results.into_iter().next().unwrap();
        assert!(errors.is_empty(), "parallel retail errors: {errors:?}");
        assert_eq!(parallel_count, serial_count);
        assert_eq!(parallel_parser.into_definitions(), serial_definitions);
    }
}

#[cfg(test)]
mod body_inheritance_tests {
    use super::*;
    #[test]
    fn inherited_initial_body_health_binds_before_receiving_construction() {
        let mut parser = IniParser::new();
        let body_source = "Object BodyParent\nBody = ActiveBody BodyTag\nMaxHealth = 260\nInitialHealth = 90\nEnd\nEnd\nChildObject BodyChild BodyParent\nEnd";
        parser
            .parse_ini_content(body_source, "inherited-body.ini")
            .unwrap();
        let parent = parser.get_definition("BodyParent").unwrap().clone();
        let child = parser.get_definition("BodyChild").unwrap().clone();
        let effective = WW3DAssetManager::merge_definition_inheritance(parent, child);
        let template = crate::game_logic::GameLogic::build_template_from_object_definition(
            "BodyChild",
            &effective,
            None,
        );
        assert_eq!(template.body_initial_health, Some(90.0));
        let mut world = crate::game_logic::GameLogic::new();
        world.templates.insert("BodyChild".into(), template);
        world
            .admit_receiving_module_content(
                crate::assets::ReceivingObjectContent::from_sources([(
                    "inherited-body.ini".into(),
                    body_source.to_owned(),
                )])
                .unwrap(),
            )
            .unwrap();
        let id = world
            .create_object("BodyChild", crate::game_logic::Team::USA, glam::Vec3::ZERO)
            .unwrap();
        let owner = world.host_object(id).unwrap();
        assert_eq!(owner.health.current, 90.0);
        assert_eq!(owner.health.maximum, 260.0);
        assert_eq!(owner.initial_health, 90.0);
    }
}

#[cfg(test)]
mod client_module_inheritance_tests {
    use super::*;

    #[test]
    fn effective_client_modules_retain_parent_data_and_child_replacement_bodies() {
        let mut parser = IniParser::new();
        parser.parse_ini_content("Object ParentClient\nDraw = W3DModelDraw OldDraw\nDefaultConditionState\nModel = Parent\nEnd\nEnd\nClientUpdate = SwayClientUpdate SharedUpdate\nMaxAngle = 4\nEnd\nInheritableModule\nClientUpdate = SwayClientUpdate RetainedUpdate\nMaxAngle = 2\nEnd\nEnd\nEnd\nChildObject ChildClient ParentClient\nDraw = W3DModelDraw NewDraw\nDefaultConditionState\nModel = Child\nEnd\nEnd\nReplaceModule SharedUpdate\nClientUpdate = SwayClientUpdate ReplacedUpdate\nMaxAngle = 9\nEnd\nEnd\nEnd", "inherit-client.ini").unwrap();
        let parent = parser.get_definition("ParentClient").unwrap().clone();
        let child = parser.get_definition("ChildClient").unwrap().clone();
        let effective = WW3DAssetManager::merge_definition_inheritance(parent.clone(), child);
        assert_eq!(
            effective
                .client_modules
                .iter()
                .map(|m| m.module_tag.as_deref().unwrap())
                .collect::<Vec<_>>(),
            ["RetainedUpdate", "NewDraw", "ReplacedUpdate"]
        );
        assert!(effective.client_modules[2].body.contains("MaxAngle = 9"));
        assert!(effective.client_modules[0].body.contains("MaxAngle = 2"));
        assert!(effective.client_modules[1].body.contains("Model = Child"));
        assert!(parent.client_modules[0].body.contains("Model = Parent"));
        assert!(parent.client_modules[1].body.contains("MaxAngle = 4"));
    }
    fn resolve(parent: &str, child: &str) -> ObjectDefinition {
        let mut parser = IniParser::new();
        parser.parse_ini_content(&format!("Object ParentClient\n{parent}\nEnd\nChildObject ChildClient ParentClient\n{child}\nEnd"), "client-policy.ini").unwrap();
        WW3DAssetManager::merge_definition_inheritance(
            parser.get_definition("ParentClient").unwrap().clone(),
            parser.get_definition("ChildClient").unwrap().clone(),
        )
    }

    #[test]
    fn copied_client_policy_observes_kindof_at_declaration_not_final_value() {
        let parent = "KindOf = VEHICLE\nOverrideableByLikeKind\nDraw = W3DTruckDraw Kept\nDust = D\nEnd\nEnd";
        let before = resolve(parent, "KindOf = STRUCTURE\nDraw = W3DModelDraw New\nEnd");
        let after = resolve(parent, "Draw = W3DModelDraw New\nEnd\nKindOf = STRUCTURE");
        assert_eq!(
            before
                .client_modules
                .iter()
                .map(|m| m.module_tag.as_deref().unwrap())
                .collect::<Vec<_>>(),
            ["New"]
        );
        assert_eq!(
            after
                .client_modules
                .iter()
                .map(|m| m.module_tag.as_deref().unwrap())
                .collect::<Vec<_>>(),
            ["Kept", "New"]
        );
    }

    #[test]
    fn copied_client_policy_observes_trainability_and_preserves_inheritable_order() {
        let parent = "IsTrainable = No\nInheritableModule\nClientUpdate = SwayClientUpdate ModuleTag_DefaultAutoHealBehavior\nMaxAngle = 3\nEnd\nEnd\nInheritableModule\nClientUpdate = SwayClientUpdate AlwaysKept\nMaxAngle = 4\nEnd\nEnd";
        let before = resolve(
            parent,
            "IsTrainable = Yes\nClientUpdate = SwayClientUpdate New\nMaxAngle = 5\nEnd",
        );
        let after = resolve(
            parent,
            "ClientUpdate = SwayClientUpdate New\nMaxAngle = 5\nEnd\nIsTrainable = Yes",
        );
        assert_eq!(
            before
                .client_modules
                .iter()
                .map(|m| m.module_tag.as_deref().unwrap())
                .collect::<Vec<_>>(),
            ["ModuleTag_DefaultAutoHealBehavior", "AlwaysKept", "New"]
        );
        assert_eq!(
            after
                .client_modules
                .iter()
                .map(|m| m.module_tag.as_deref().unwrap())
                .collect::<Vec<_>>(),
            ["AlwaysKept", "New"]
        );
    }
    #[test]
    fn default_client_modules_use_copied_policy_and_incremental_kindof_context() {
        let mut parser = IniParser::new();
        parser.parse_ini_content("Object DefaultThingTemplate\nKindOf = VEHICLE\nOverrideableByLikeKind\nDraw = W3DTruckDraw Kept\nEnd\nEnd\nClientUpdate = SwayClientUpdate DefaultUpdate\nMaxAngle = 2\nEnd\nEnd\nObject PlainClient\nKindOf = +STRUCTURE\nDraw = W3DModelDraw New\nEnd\nEnd", "default-client.ini").unwrap();
        let effective = WW3DAssetManager::merge_default_thing_template(
            parser
                .get_definition("DefaultThingTemplate")
                .unwrap()
                .clone(),
            parser.get_definition("PlainClient").unwrap().clone(),
        );
        assert_eq!(
            effective
                .client_modules
                .iter()
                .map(|m| m.module_tag.as_deref().unwrap())
                .collect::<Vec<_>>(),
            ["DefaultUpdate", "New"]
        );
    }
    #[test]
    fn copied_client_clearing_depends_on_load_type_not_add_wrapper() {
        let parent = "ClientUpdate = SwayClientUpdate Copied\nMaxAngle = 2\nEnd";
        let normal = resolve(
            parent,
            "AddModule\nClientUpdate = SwayClientUpdate Added\nMaxAngle = 3\nEnd\nEnd",
        );
        assert_eq!(
            normal
                .client_modules
                .iter()
                .map(|m| m.module_tag.as_deref().unwrap())
                .collect::<Vec<_>>(),
            ["Added"]
        );
        let mut parser = IniParser::new();
        parser
            .parse_ini_content(&format!("Object ParentClient\n{parent}\nEnd"), "parent.ini")
            .unwrap();
        parser.parse_ini_content_with_overrides("ChildObject ChildClient ParentClient\nAddModule\nClientUpdate = SwayClientUpdate Added\nMaxAngle = 3\nEnd\nEnd\nEnd", "override.ini", true).unwrap();
        let overridden = WW3DAssetManager::merge_definition_inheritance(
            parser.get_definition("ParentClient").unwrap().clone(),
            parser.get_definition("ChildClient").unwrap().clone(),
        );
        assert_eq!(
            overridden
                .client_modules
                .iter()
                .map(|m| m.module_tag.as_deref().unwrap())
                .collect::<Vec<_>>(),
            ["Copied", "Added"]
        );
    }
    #[test]
    fn grandchild_client_policy_inherits_resolved_incremental_kindof_mask() {
        let mut parser = IniParser::new();
        parser.parse_ini_content("Object ParentClient\nKindOf = VEHICLE\nOverrideableByLikeKind\nDraw = W3DTruckDraw Kept\nEnd\nEnd\nEnd\nChildObject ChildClient ParentClient\nKindOf = +STRUCTURE\nEnd\nChildObject GrandchildClient ChildClient\nKindOf = -STRUCTURE\nDraw = W3DModelDraw New\nEnd\nEnd", "grandchild-client.ini").unwrap();
        let child = WW3DAssetManager::merge_definition_inheritance(
            parser.get_definition("ParentClient").unwrap().clone(),
            parser.get_definition("ChildClient").unwrap().clone(),
        );
        let grandchild = WW3DAssetManager::merge_definition_inheritance(
            child,
            parser.get_definition("GrandchildClient").unwrap().clone(),
        );
        assert_eq!(
            grandchild
                .client_modules
                .iter()
                .map(|m| m.module_tag.as_deref().unwrap())
                .collect::<Vec<_>>(),
            ["Kept", "New"]
        );
        let names = grandchild
            .client_module_parse_context
            .kind_of
            .to_string_list();
        assert!(names.iter().any(|name| name == "VEHICLE"));
        assert!(!names.iter().any(|name| name == "STRUCTURE"));
    }

    #[test]
    fn nested_wrapper_client_context_survives_child_and_create_override_replay() {
        use game_engine::common::thing::thing_template::ObjectIniFields;
        let mut parser = IniParser::new();
        parser.parse_ini_content("Object ParentClient\nAddModule\nKindOf = VEHICLE\nIsTrainable = Yes\nEnd\nOverrideableByLikeKind\nDraw = W3DTruckDraw Kept\nEnd\nEnd\nInheritableModule\nClientUpdate = SwayClientUpdate ModuleTag_DefaultAutoHealBehavior\nEnd\nEnd\nEnd\nChildObject ChildClient ParentClient\nDraw = W3DModelDraw New\nEnd\nClientUpdate = SwayClientUpdate Added\nEnd\nEnd", "nested-client-context.ini").unwrap();
        let mut child = WW3DAssetManager::merge_definition_inheritance(
            parser.get_definition("ParentClient").unwrap().clone(),
            parser.get_definition("ChildClient").unwrap().clone(),
        );
        assert_eq!(
            child
                .client_modules
                .iter()
                .map(|m| m.module_tag.as_deref().unwrap())
                .collect::<Vec<_>>(),
            ["Kept", "ModuleTag_DefaultAutoHealBehavior", "New", "Added"]
        );
        assert!(child.client_module_parse_context.trainable);
        let (properties, _) =
            ObjectIniFields::capture_body(&["AddModule", "KindOf = +STRUCTURE", "End", "End"], 0);
        child.apply_create_override_properties(&properties);
        let names = child.client_module_parse_context.kind_of.to_string_list();
        assert!(names.iter().any(|name| name == "VEHICLE"));
        assert!(names.iter().any(|name| name == "STRUCTURE"));
        assert!(child.client_module_parse_context.trainable);
    }
}

#[cfg(test)]
mod captured_source_lineage_tests {
    use super::*;

    #[test]
    fn resolved_source_keeps_default_parent_child_and_override_as_separate_operations() {
        let mut parser = IniParser::new();
        parser.parse_ini_content("Object DefaultThingTemplate\nBody = InactiveBody DefaultBody\nEnd\nEnd\nObject Parent\nDraw = W3DModelDraw ParentDraw\nEnd\nEnd\nChildObject Child Parent\nClientUpdate = SwayClientUpdate ChildUpdate\nEnd\nEnd", "lineage.ini").unwrap();
        let default = parser
            .get_definition("DefaultThingTemplate")
            .unwrap()
            .clone();
        let parent = WW3DAssetManager::merge_default_thing_template(
            default,
            parser.get_definition("Parent").unwrap().clone(),
        );
        let child = WW3DAssetManager::merge_definition_inheritance(
            parent,
            parser.get_definition("Child").unwrap().clone(),
        );
        let history = child.source_declarations.as_ref().unwrap();
        assert_eq!(
            history
                .iter()
                .map(|source| source.name.as_str())
                .collect::<Vec<_>>(),
            ["DefaultThingTemplate", "Parent", "Child"]
        );
        assert_eq!(
            history[2].kind,
            crate::assets::ini_parser::CapturedObjectKind::ChildObject
        );
        assert_eq!(
            parser
                .get_definition("Child")
                .unwrap()
                .source_declarations
                .as_ref()
                .unwrap()
                .len(),
            1
        );
    }
}

#[cfg(test)]
mod strict_receiving_source_tests {
    use super::*;
    use game_engine::common::thing::module_factory::ModuleFactory;
    use game_engine::common::thing::thing_template::ObjectIniFields;

    fn catalog() -> ModuleFactory {
        let mut factory = ModuleFactory::new();
        gamelogic::contain_module_overrides::register_native_module_overrides(&mut factory)
            .unwrap();
        game_client::drawable::register_native_client_update_modules(&mut factory).unwrap();
        factory
    }

    fn parse(name: &str, body: &str) -> ObjectDefinition {
        let mut parser = IniParser::new();
        parser
            .parse_ini_content(
                &format!("Object {name}\n{body}\nEnd"),
                "strict-receiving.ini",
            )
            .unwrap();
        parser.get_definition(name).unwrap().clone()
    }

    #[test]
    fn strict_receiving_source_preserves_native_ini_error_and_source_context() {
        use game_engine::common::ini::INIError;
        use game_engine::common::thing::module_factory::ReceivingModuleError;

        let bad = parse("Receiving", "ClientUpdate = SwayClientUpdate ClientTag\nUnknownField = 7\nEnd");
        let error = match bad.validate_receiving_module_source(&catalog()) {
            Err(error) => error,
            Ok(_) => panic!("unknown native module field must be rejected"),
        };
        assert!(error.to_string().contains("strict-receiving.ini:1 Object Receiving"));
        let mut cause = &error;
        while let ReceivingModuleError::Context(_, inner) = cause {
            cause = inner;
        }
        assert_eq!(*cause, ReceivingModuleError::Ini(INIError::UnknownToken));
    }

    #[test]
    fn strict_receiving_source_uses_actual_typed_catalog_and_leaves_same_name_worlds_untouched() {
        let valid_body = "Body = ActiveBody BodyTag\nMaxHealth = 40\nInitialHealth = 40\nEnd\nClientUpdate = SwayClientUpdate ClientTag\nEnd";
        let valid = parse("Receiving", valid_body);
        let factory = catalog();
        let candidate = valid.validate_receiving_module_source(&factory).unwrap();
        let summary = candidate.summary();
        assert_eq!(summary.name, "Receiving");
        assert_eq!(summary.behavior.len(), 1);
        assert_eq!(summary.client_update.len(), 1);
        let mut world = crate::game_logic::GameLogic::new();
        world.templates.insert(
            "Receiving".into(),
            crate::game_logic::GameLogic::build_template_from_object_definition(
                "Receiving",
                &valid,
                None,
            ),
        );
        world
            .admit_receiving_module_content(
                crate::assets::ReceivingObjectContent::from_sources([(
                    "strict-receiving.ini".into(),
                    format!("Object Receiving\n{valid_body}\nEnd"),
                )])
                .unwrap(),
            )
            .unwrap();
        let id = world
            .create_object("Receiving", crate::game_logic::Team::USA, glam::Vec3::ZERO)
            .unwrap();
        let previous = world.host_object(id).unwrap().clone();
        let peer_body = "Body = ActiveBody PeerBody\nMaxHealth = 90\nInitialHealth = 70\nEnd\nClientUpdate = SwayClientUpdate PeerTag\nEnd";
        let peer_definition = parse("Receiving", peer_body);
        let mut peer = crate::game_logic::GameLogic::new();
        peer.templates.insert(
            "Receiving".into(),
            crate::game_logic::GameLogic::build_template_from_object_definition(
                "Receiving",
                &peer_definition,
                None,
            ),
        );
        peer.admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "strict-receiving.ini".into(),
                format!("Object Receiving\n{peer_body}\nEnd"),
            )])
            .unwrap(),
        )
        .unwrap();
        let peer_id = peer
            .create_object("Receiving", crate::game_logic::Team::USA, glam::Vec3::ZERO)
            .unwrap();
        assert_eq!(id, peer_id);
        for malformed in [
            "Body = ActiveBody Shared\nMaxHealth = 40\nEnd\nDraw = W3DModelDraw Shared\nEnd",
            "ClientUpdate = SwayClientUpdate ClientTag\nUnknownField = 7\nEnd",
            "Draw = MissingNativeClass DrawTag\nEnd",
        ] {
            let bad = parse("Receiving", malformed);
            assert!(bad.validate_receiving_module_source(&factory).is_err());
            assert_eq!(world.host_objects().registered_len(), 1);
            assert_eq!(
                world.host_object(id).unwrap().health.current,
                previous.health.current
            );
            assert_eq!(
                world.host_object(id).unwrap().visual_object_generation,
                previous.visual_object_generation
            );
        }
        assert_eq!(peer.host_object(peer_id).unwrap().health.current, 70.0);
        assert_eq!(peer.host_object(peer_id).unwrap().health.maximum, 90.0);
        assert_eq!(
            valid
                .validate_receiving_module_source(&factory)
                .unwrap()
                .summary()
                .client_update
                .len(),
            1
        );
        assert!(
            parse("Receiving", "ClientUpdate = SwayClientUpdate PeerTag\nEnd")
                .validate_receiving_module_source(&catalog())
                .is_ok()
        );
    }

    #[test]
    fn strict_receiving_source_replays_parent_then_exact_override_and_rejects_reskin_grammar() {
        let mut parser = IniParser::new();
        parser.parse_ini_content("Object Parent\nBody = ActiveBody BodyTag\nMaxHealth = 40\nEnd\nClientUpdate = SwayClientUpdate Original\nEnd\nEnd\nChildObject Child Parent\nAddModule\nDraw = W3DDefaultDraw DrawTag\nEnd\nEnd\nEnd\nObjectReskin Bad Parent\nClientUpdate = SwayClientUpdate Forbidden\nEnd\nEnd", "strict-lineage.ini").unwrap();
        let parent = parser.get_definition("Parent").unwrap().clone();
        let mut child = WW3DAssetManager::merge_definition_inheritance(
            parent.clone(),
            parser.get_definition("Child").unwrap().clone(),
        );
        let lines = [
            "RemoveModule Original",
            "AddModule",
            "ClientUpdate = SwayClientUpdate Replacement",
            "End",
            "End",
            "End",
        ];
        let (properties, _) = ObjectIniFields::capture_body(&lines, 0);
        child.apply_create_override_properties(&properties);
        let summary = child
            .validate_receiving_module_source(&catalog())
            .unwrap()
            .summary();
        assert_eq!(summary.name, "Child");
        assert_eq!(summary.draw.len(), 1);
        assert_eq!(summary.client_update.len(), 1);
        assert_eq!(summary.client_update[0].module_tag.as_str(), "Replacement");
        let bad = WW3DAssetManager::merge_definition_inheritance(
            parent,
            parser.get_definition("Bad").unwrap().clone(),
        );
        assert!(bad.validate_receiving_module_source(&catalog()).is_err());
        assert!(
            ObjectDefinition::new("Uncaptured".into())
                .validate_receiving_module_source(&catalog())
                .is_err()
        );
    }
}

#[cfg(all(test, feature = "game_client"))]
#[path = "ww3d_asset_manager/native_template_data_tests.rs"]
mod native_template_data_tests;

#[cfg(test)]
#[path = "ww3d_asset_manager/draw_survivor_projection_tests.rs"]
mod draw_survivor_projection_tests;
