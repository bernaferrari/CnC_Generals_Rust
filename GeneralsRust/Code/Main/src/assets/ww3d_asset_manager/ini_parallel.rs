use super::WW3DAssetManager;
use crate::assets::ini_parser::IniParser;
use log::debug;

/// Files smaller than this stay whole-file work items.  Above it, cleanly
/// independent Object blocks can become additional parallel work items; the
/// value is deliberately much larger than a chunk so tiny INIs do not pay
/// split/merge scheduling costs.
#[cfg(not(target_arch = "wasm32"))]
pub(super) const OBJECT_INI_INTRA_FILE_PARALLEL_MIN_BYTES: usize = 96 * 1024;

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
pub(super) struct ObjectIniBlockExtent {
    pub(super) start_line: usize,
    pub(super) start_byte: usize,
    pub(super) end_byte: usize,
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
pub(super) struct ObjectIniWorkUnit {
    pub(super) file_index: usize,
    pub(super) chunk_index: usize,
    start_byte: usize,
    end_byte: usize,
    pub(super) line_number_base: usize,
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
pub(super) fn scan_object_ini_block_extents(content: &str) -> Option<Vec<ObjectIniBlockExtent>> {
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
pub(super) fn object_ini_work_units(sources: &[(&String, String)]) -> Vec<ObjectIniWorkUnit> {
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
    pub(super) fn parse_object_ini_sources(
        sources: &[(&String, String)],
    ) -> Vec<(IniParser, usize, Vec<String>)> {
        // Browser WASM runs on one thread and cannot spawn native workers.
        vec![Self::parse_object_ini_chunk(sources)]
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn parse_object_ini_sources(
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
}
