//! GameText lookup helper.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::language_filter::get_language_filter;
use game_engine::common::common_services::{CommonServices, common_services};
use game_engine::common::global_data;
#[cfg(test)]
use game_engine::common::language::Language;
use game_engine::common::language::{LanguageId, get_current_language};
use game_engine::common::system::big_file_system::BigFile;

const CSF_ID: u32 = u32::from_le_bytes(*b" FSC");
const CSF_LABEL: u32 = u32::from_le_bytes(*b" LBL");
const CSF_STRING: u32 = u32::from_le_bytes(*b" RTS");
const CSF_STRING_WITH_WAVE: u32 = u32::from_le_bytes(*b"WRTS");

#[derive(Debug, Default)]
pub struct GameText {
    map_strings: HashMap<String, String>,
    csf_strings: HashMap<String, String>,
    /// Lowercase-key mirrors of the tables above: C++ `compareLUT` sorts and
    /// bsearches with `stricmp` (GameText.cpp:1373-1379), so label lookup is
    /// case-insensitive. Rebuilt whenever the primary tables are replaced.
    map_strings_lower: HashMap<String, String>,
    csf_strings_lower: HashMap<String, String>,
    no_string_list: HashMap<String, String>,
}

impl GameText {
    /// Look up text in this client's catalog, without consulting the ambient
    /// Language table used by legacy callers.
    pub fn fetch_owned(&mut self, key: &str) -> String {
        self.fetch_with_exists_owned(key).0
    }

    pub fn fetch_with_exists_owned(&mut self, key: &str) -> (String, bool) {
        let key = key.trim();
        if key.is_empty() {
            return (String::new(), false);
        }
        if let Some(text) = self.lookup_owned(key) {
            return (text.to_owned(), true);
        }
        let missing = format!("MISSING: '{key}'");
        self.no_string_list
            .entry(key.to_owned())
            .or_insert_with(|| missing.clone());
        (missing, false)
    }

    fn lookup_owned(&self, key: &str) -> Option<&str> {
        let lookup = key.strip_prefix("LOC:").unwrap_or(key);
        self.csf_strings.get(key)
            .or_else(|| self.csf_strings.get(lookup))
            .or_else(|| self.map_strings.get(key))
            .or_else(|| self.map_strings.get(lookup))
            .or_else(|| {
                let lower = lookup.to_ascii_lowercase();
                self.csf_strings_lower.get(&lower)
                    .or_else(|| self.map_strings_lower.get(&lower))
            })
            .map(String::as_str)
    }

    /// CSF-only owned lookup for C++ MapCache's catalog-first name pass. Map
    /// strings are loaded separately from the scanned map's adjacent map.str.
    pub fn fetch_csf_owned(&mut self, key: &str) -> (String, bool) {
        let key = key.trim();
        if key.is_empty() {
            return (String::new(), false);
        }
        let lookup = key.strip_prefix("LOC:").unwrap_or(key);
        let found = self
            .csf_strings
            .get(key)
            .or_else(|| self.csf_strings.get(lookup))
            .or_else(|| self.csf_strings_lower.get(&lookup.to_ascii_lowercase()))
            .map(String::as_str);
        if let Some(text) = found {
            (text.to_owned(), true)
        } else {
            (format!("MISSING: '{key}'"), false)
        }
    }

    pub fn load_map_strings(&mut self, path: impl AsRef<Path>) -> Result<(), Box<dyn std::error::Error>> {
        self.map_strings.clear();
        self.map_strings_lower.clear();
        let content = fs::read_to_string(path)?;
        self.replace_map_strings(&content);
        Ok(())
    }

    /// Decode labels already read by this game's mounted file provider.
    pub fn replace_map_strings(&mut self, contents: &str) {
        self.map_strings.clear();
        parse_string_file(contents, &mut self.map_strings);
        self.map_strings_lower = self.map_strings.iter()
            .map(|(label, value)| (label.to_ascii_lowercase(), value.clone()))
            .collect();
    }

    pub fn reset_owned(&mut self) {
        self.map_strings.clear();
        self.map_strings_lower.clear();
        self.no_string_list.clear();
    }

    /// Unbound lookup for callers that do not yet borrow their client's
    /// catalog: only the CSF table this instance published into its own
    /// `CommonServices` Language strings (`publish_legacy_language_strings`).
    /// Map strings are owned per client; read them with [`Self::fetch_owned`].
    pub fn fetch(key: &str) -> String {
        Self::fetch_with_exists(key).0
    }

    /// C++ `GameTextManager::fetch(label, exists)` over the published CSF
    /// table — missing labels become `MISSING: 'key'` (GameText.cpp:1268).
    pub fn fetch_with_exists(key: &str) -> (String, bool) {
        let key = key.trim();
        if key.is_empty() {
            return (String::new(), false);
        }
        if let Some(text) = Self::lookup_published_csf(key) {
            return (text, true);
        }
        (format!("MISSING: '{key}'"), false)
    }

    /// C++ `GameTextManager::getStringsWithLabelPrefix` over this catalog.
    pub fn get_strings_with_label_prefix(&self, prefix: &str) -> Vec<String> {
        let mut labels: Vec<String> = self
            .map_strings
            .keys()
            .chain(self.csf_strings.keys())
            .filter(|label| label.starts_with(prefix))
            .cloned()
            .collect();
        labels.sort();
        labels.dedup();
        labels
    }

    /// C++ `GameTextManager::initMapStringFile` for this catalog only.
    pub fn init_map_string_file_owned(&mut self, path: &str) -> Result<(), Box<dyn std::error::Error>> {
        self.load_map_strings(path)
    }

    pub fn load_runtime_strings(&mut self) -> Result<usize, Box<dyn std::error::Error>> {
        // C++ `Language::init` reads `Data\<lang>\generals.csf` through the
        // archive filesystem. Resolve the loose extraction first, then the
        // virtual filesystem, then the active language's install archives.
        // Some repacks need recovery when their directory points elsewhere.
        let loose = find_csf_path()
            .and_then(|path| fs::read(&path).ok())
            .and_then(|bytes| parse_csf_strings(&bytes));
        // A repacked BIG can expose a valid but incomplete CSF through its
        // directory entry. C++ resolves the complete Data/<lang>/generals.csf;
        // recover that table from the archive image and keep the richest
        // valid source instead of accepting the first parseable fragment.
        // A loose file is an intentional override and keeps C++ filesystem
        // precedence, even when a mod's string table is smaller than retail.
        let mod_active = {
            let data = global_data::read();
            !data.writable.mod_big.is_empty() || !data.writable.mod_dir.is_empty()
        };
        let virtual_csf = if loose.is_some() {
            None
        } else {
            load_csf_through_engine_filesystem()
        };
        let entries = if loose.is_some() {
            loose
        } else if mod_active && virtual_csf.is_some() {
            // C++ -mod archives precede retail. A mod may intentionally ship
            // fewer labels, so retain the virtual filesystem's mod table.
            virtual_csf
        } else {
            prefer_richer_csf(virtual_csf, parse_csf_from_install_archives())
        };
        let Some(entries) = entries else {
            return Ok(0);
        };
        self.csf_strings_lower = entries.iter()
            .map(|(label, value)| (label.to_ascii_lowercase(), value.clone()))
            .collect();
        let count = entries.len();
        self.csf_strings = entries;
        self.no_string_list.clear();
        Ok(count)
    }

    /// Publish the client's CSF labels during initial setup.
    pub fn publish_legacy_language_strings(&self) {
        self.publish_legacy_language_strings_in(&common_services());
    }

    /// Publish CSF labels for one receiving world. Map strings stay client-owned.
    pub fn publish_legacy_language_strings_in(&self, services: &CommonServices) {
        services
            .system
            .language_strings
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone_from(&self.csf_strings);
    }

    fn lookup_published_csf(key: &str) -> Option<String> {
        let lookup = key.strip_prefix("LOC:").unwrap_or(key);
        let services = common_services();
        let table = services
            .system
            .language_strings
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        table.get(lookup).or_else(|| table.get(key)).cloned()
    }
}

fn prefer_richer_csf(
    current: Option<HashMap<String, String>>,
    candidate: Option<HashMap<String, String>>,
) -> Option<HashMap<String, String>> {
    match (current, candidate) {
        (Some(current), Some(candidate)) if current.len() >= candidate.len() => Some(current),
        (_, Some(candidate)) => Some(candidate),
        (current, None) => current,
    }
}

/// Test fixtures stage labels in this instance's published CSF table, the
/// one unbound `GameText::fetch` reads.
#[cfg(test)]
pub(crate) fn publish_string_file_for_test(path: &Path) {
    let mut labels = HashMap::new();
    parse_string_file(&fs::read_to_string(path).expect("read string fixture"), &mut labels);
    for (label, value) in labels {
        Language::register_localized_string(label, value);
    }
}

fn parse_string_file(contents: &str, out: &mut HashMap<String, String>) {
    let chars: Vec<char> = contents.chars().collect();
    let mut pos = 0usize;

    while let Some(raw_line) = read_line_chars(&chars, &mut pos) {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with("//") {
            continue;
        }

        let label = line.to_string();
        let mut read_string = false;
        while let Some(raw_value_line) = read_line_chars(&chars, &mut pos) {
            let value_line = raw_value_line.trim();
            if value_line.starts_with('"') {
                let mut initial = String::with_capacity(value_line.len());
                initial.push_str(&value_line[1..]);
                initial.push('\n');
                let value = read_to_end_of_quote(&initial, &chars, &mut pos);
                if !read_string {
                    let translated = translate_copy(&value);
                    let mut code_units: Vec<u16> = translated.encode_utf16().collect();
                    strip_spaces(&mut code_units);
                    let mut text = String::from_utf16_lossy(&code_units);
                    get_language_filter()
                        .read()
                        .unwrap_or_else(|poison| poison.into_inner())
                        .filter_line(&mut text);
                    out.insert(label.clone(), text);
                    read_string = true;
                }
            } else if value_line.eq_ignore_ascii_case("END") {
                break;
            }
        }
    }
}

fn read_line_chars(chars: &[char], pos: &mut usize) -> Option<String> {
    if *pos >= chars.len() {
        return None;
    }
    let mut line = String::new();
    while *pos < chars.len() {
        let ch = chars[*pos];
        *pos += 1;
        if ch == '\n' {
            break;
        }
        line.push(ch);
    }
    Some(line)
}

fn next_quoted_char(
    initial: &[char],
    initial_pos: &mut usize,
    chars: &[char],
    pos: &mut usize,
) -> Option<char> {
    if *initial_pos < initial.len() {
        let ch = initial[*initial_pos];
        *initial_pos += 1;
        Some(ch)
    } else if *pos < chars.len() {
        let ch = chars[*pos];
        *pos += 1;
        Some(ch)
    } else {
        None
    }
}

/// C++ `GameTextManager::readToEndOfQuote` (GameText.cpp:491-603): consume
/// across physical lines until an unescaped quote, converting every whitespace
/// character inside the quoted value — including the newlines — to U+0020.
fn read_to_end_of_quote(initial_line: &str, chars: &[char], pos: &mut usize) -> String {
    let initial: Vec<char> = initial_line.chars().collect();
    let mut initial_pos = 0usize;
    let mut slash = false;
    let mut value = String::new();

    while let Some(mut ch) = next_quoted_char(&initial, &mut initial_pos, chars, pos) {
        if ch == '\n' {
            slash = false;
            ch = ' ';
        } else if ch == '\\' && !slash {
            slash = true;
        } else if ch == '\\' && slash {
            slash = false;
        } else if ch == '"' && !slash {
            break;
        } else {
            slash = false;
        }

        if ch.is_whitespace() {
            ch = ' ';
        }
        value.push(ch);
    }

    // C++ then scans the remainder of the closing line for the optional wave
    // filename. Speech is not represented in this table yet, but consuming the
    // line is required so parsing resumes at the next physical line.
    while let Some(ch) = next_quoted_char(&initial, &mut initial_pos, chars, pos) {
        if ch == '\n' {
            break;
        }
    }

    value
}

/// C++ `GameTextManager::translateCopy` (GameText.cpp:731-782): backslash
/// escapes are decoded only after `readToEndOfQuote` has flattened physical
/// whitespace. Unknown escapes lose the backslash and keep the escaped byte.
fn translate_copy(value: &str) -> String {
    let mut out = String::new();
    let mut slash = false;
    for ch in value.chars() {
        if slash {
            slash = false;
            match ch {
                '\\' => out.push('\\'),
                '\'' => out.push('\''),
                '"' => out.push('"'),
                '?' => out.push('?'),
                't' => out.push('\t'),
                'n' => out.push('\n'),
                other => out.push(other),
            }
        } else if ch != '\\' {
            out.push(ch);
        } else {
            slash = true;
        }
    }
    out
}

#[derive(Debug)]
struct CsfCursor<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> CsfCursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn read_u32(&mut self) -> Option<u32> {
        let end = self.offset.checked_add(4)?;
        let value = self.bytes.get(self.offset..end)?;
        self.offset = end;
        Some(u32::from_le_bytes(value.try_into().ok()?))
    }

    fn read_u16(&mut self) -> Option<u16> {
        let end = self.offset.checked_add(2)?;
        let value = self.bytes.get(self.offset..end)?;
        self.offset = end;
        Some(u16::from_le_bytes(value.try_into().ok()?))
    }

    fn read_bytes(&mut self, len: usize) -> Option<&'a [u8]> {
        let end = self.offset.checked_add(len)?;
        let value = self.bytes.get(self.offset..end)?;
        self.offset = end;
        Some(value)
    }
}

fn find_csf_path() -> Option<PathBuf> {
    let (language_folder, language_relatives) = match get_current_language() {
        LanguageId::German => (
            "German",
            vec![
                "windows_game/extracted_big_files/GermanZH/Data/German/generals.csf",
                "windows_game/extracted_big_files_v2/GermanZH/Data/German/generals.csf",
            ],
        ),
        LanguageId::French => (
            "French",
            vec![
                "windows_game/extracted_big_files/FrenchZH/Data/French/generals.csf",
                "windows_game/extracted_big_files_v2/FrenchZH/Data/French/generals.csf",
            ],
        ),
        LanguageId::Spanish => (
            "Spanish",
            vec![
                "windows_game/extracted_big_files/SpanishZH/Data/Spanish/generals.csf",
                "windows_game/extracted_big_files_v2/SpanishZH/Data/Spanish/generals.csf",
            ],
        ),
        LanguageId::Italian => (
            "Italian",
            vec![
                "windows_game/extracted_big_files/ItalianZH/Data/Italian/generals.csf",
                "windows_game/extracted_big_files_v2/ItalianZH/Data/Italian/generals.csf",
            ],
        ),
        _ => (
            "English",
            vec![
                "windows_game/extracted_big_files/EnglishZH/Data/English/generals.csf",
                "windows_game/extracted_big_files/W3DEnglishZH/Data/English/generals.csf",
                "windows_game/extracted_big_files_v2/EnglishZH/Data/English/generals.csf",
                "windows_game/extracted_big_files_v2/W3DEnglishZH/Data/English/generals.csf",
            ],
        ),
    };

    let cwd = std::env::current_dir().ok()?;
    let mut candidates = Vec::new();
    // C++ LocalFileSystem precedes ArchiveFileSystem. Check the active game's
    // normal loose path before extracted retail copies.
    candidates.push(cwd.join("Data").join(language_folder).join("generals.csf"));
    for root in game_engine::common::system::install_layout::zh_install_roots() {
        candidates.push(root.join("Data").join(language_folder).join("generals.csf"));
    }
    for ancestor in cwd.ancestors() {
        for relative in &language_relatives {
            candidates.push(ancestor.join(relative));
        }
    }
    for relative in &language_relatives {
        candidates.push(Path::new(relative).to_path_buf());
    }

    candidates.into_iter().find(|candidate| candidate.is_file())
}

fn csf_language() -> &'static str {
    match get_current_language() {
        LanguageId::German => "german",
        LanguageId::French => "french",
        LanguageId::Spanish => "spanish",
        LanguageId::Italian => "italian",
        _ => "english",
    }
}

/// C++-parity attempt: read `Data/<lang>/generals.csf` through the engine
/// virtual filesystem (loose dirs, then BIG archives).
fn load_csf_through_engine_filesystem() -> Option<HashMap<String, String>> {
    let language = csf_language();
    let virtual_name = format!("Data/{language}/generals.csf");
    let file_system = game_engine::common::system::file_system::get_file_system();
    let mut fs_guard = file_system.lock().ok()?;
    let mut file = fs_guard.open_file(
        &virtual_name,
        game_engine::common::system::file::FileAccess::READ
            .combine(game_engine::common::system::file::FileAccess::BINARY),
    )?;
    let bytes = file.read_entire_and_close().ok()?;
    parse_csf_strings(&bytes)
}

fn is_csf_archive_for_language(name: &str, language: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.ends_with(".big")
        && name.contains(language)
        && !name.starts_with("audio")
        && !name.starts_with("speech")
}

// The existing recovery policy keeps searching past small tables.
const CSF_FRAGMENT_LIMIT: usize = 512;

fn parse_csf_from_install_archives() -> Option<HashMap<String, String>> {
    let language = csf_language();
    let mut archives: Vec<PathBuf> = Vec::new();
    for root in game_engine::common::system::install_layout::zh_install_roots() {
        let Ok(entries) = fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let archive_name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if is_csf_archive_for_language(&archive_name, language) {
                archives.push(path);
            }
        }
    }

    // Search the active language's Zero Hour table first. A different
    // language's richer table must never replace the selected locale.
    archives.sort_by_key(|path| {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        (!name.ends_with(&format!("{language}zh.big")), name.len())
    });

    let member = format!("Data/{language}/generals.csf");
    let mut best = None;
    for path in archives {
        best = prefer_richer_csf(best, load_archive_csf(&path, &member));
        if best
            .as_ref()
            .is_some_and(|table| table.len() > CSF_FRAGMENT_LIMIT)
        {
            break;
        }
    }
    best
}

fn load_archive_csf(path: &Path, member: &str) -> Option<HashMap<String, String>> {
    let mut archive = BigFile::new();
    if archive.open(path).is_ok()
        && let Some(table) = indexed_archive_csf(&archive, path, member)
    {
        return Some(table);
    }

    // Damaged repacks can contain an unindexed table. Even during recovery,
    // never import a different language's explicitly named generals.csf.
    let foreign: Vec<_> = archive
        .entries()
        .iter()
        .filter_map(|entry| {
            let name = entry.filename.replace('\\', "/").to_ascii_lowercase();
            let start = u64::from(entry.offset);
            (name.starts_with("data/")
                && name.ends_with("/generals.csf")
                && !name.eq_ignore_ascii_case(member))
            .then_some(start..start + u64::from(entry.size))
        })
        .collect();
    let bytes = fs::read(path).ok()?;
    let mut best = None;
    let mut start = 0;
    for _ in 0..32 {
        let Some(offset) = bytes[start..]
            .windows(4)
            .position(|window| window == CSF_ID.to_le_bytes())
        else {
            break;
        };
        let absolute = start + offset;
        start = absolute + 1;
        if !foreign
            .iter()
            .any(|range| range.contains(&(absolute as u64)))
        {
            best = prefer_richer_csf(best, parse_csf_strings(&bytes[absolute..]));
        }
    }
    best
}

/// Read only the requested member of an intact BIG. A repack can leave a
/// valid fragment in the directory and the complete table in an unindexed
/// gap, a member's tail, or beyond the last entry. Recover those by signature.
fn indexed_archive_csf(
    archive: &BigFile,
    path: &Path,
    member: &str,
) -> Option<HashMap<String, String>> {
    let length = fs::metadata(path).ok()?.len();
    let mut entries: Vec<_> = archive.entries().iter().collect();
    entries.sort_by_key(|entry| entry.offset);

    // BIGF has a 16-byte header, two u32s and a C string per entry, and
    // an optional eight-byte directory trailer. Payloads may be word aligned.
    let directory_end = 16
        + entries
            .iter()
            .map(|entry| 9 + entry.filename.len() as u64)
            .sum::<u64>();
    let mut end = directory_end;
    for (index, entry) in entries.iter().enumerate() {
        let offset = u64::from(entry.offset);
        let trailer = if index == 0 { 8 } else { 0 };
        if offset < end || offset > (end + trailer).next_multiple_of(4) {
            return None;
        }
        end = offset + u64::from(entry.size);
    }
    if end != length {
        return None;
    }

    let mut best = None;
    for entry in entries {
        if !entry
            .filename
            .replace('\\', "/")
            .eq_ignore_ascii_case(member)
        {
            continue;
        }
        let bytes = archive.extract_file_data_positional(entry).ok()?;
        let (table, consumed) = parse_csf_prefix(&bytes)?;
        if consumed != bytes.len() {
            return None;
        }
        best = prefer_richer_csf(best, Some(table));
    }
    best.filter(|table| table.len() > CSF_FRAGMENT_LIMIT)
}

/// C++ `GameTextManager::stripSpaces` (GameText.cpp:415-456), exact port on
/// the inverted UTF-16 code units before conversion: collapse runs of spaces
/// to one, drop spaces immediately before or after `\n`/`\t`, and trim
/// leading/trailing spaces. This is not Unicode whitespace trimming — only
/// U+0020 is collapsed and `\n`/`\t` themselves are preserved.
fn strip_spaces(code_units: &mut Vec<u16>) {
    const SPACE: u16 = b' ' as u16;
    const NEWLINE: u16 = b'\n' as u16;
    const TAB: u16 = b'\t' as u16;
    let mut write = 0usize;
    let mut last: u16 = 0;
    let mut skipall = true;
    for read in 0..code_units.len() {
        let ch = code_units[read];
        if ch == SPACE && (last == SPACE || skipall) {
            continue;
        }
        if ch == NEWLINE || ch == TAB {
            // remove last space
            if last == SPACE {
                write -= 1;
            }
            skipall = true;
            code_units[write] = ch;
            write += 1;
            last = ch;
            continue;
        }
        code_units[write] = ch;
        write += 1;
        last = ch;
        skipall = false;
    }
    if last == SPACE {
        write -= 1;
    }
    code_units.truncate(write);
}

fn parse_csf_strings(bytes: &[u8]) -> Option<HashMap<String, String>> {
    parse_csf_prefix(bytes).map(|(table, _)| table)
}

fn parse_csf_prefix(bytes: &[u8]) -> Option<(HashMap<String, String>, usize)> {
    let mut cursor = CsfCursor::new(bytes);
    if cursor.read_u32()? != CSF_ID {
        return None;
    }
    let _version = cursor.read_u32()?;
    let num_labels = cursor.read_u32()? as usize;
    let _num_strings = cursor.read_u32()?;
    let _skip = cursor.read_u32()?;
    let _lang_id = cursor.read_u32()?;

    // A signature in an unrelated payload can be followed by arbitrary
    // counts. Every label needs at least three u32s before its name.
    if num_labels > (bytes.len() - cursor.offset) / 12 {
        return None;
    }
    let mut entries = HashMap::with_capacity(num_labels);
    for _ in 0..num_labels {
        if cursor.read_u32()? != CSF_LABEL {
            return None;
        }
        let num_strings = cursor.read_u32()? as usize;
        let label_len = cursor.read_u32()? as usize;
        let label = String::from_utf8_lossy(cursor.read_bytes(label_len)?).into_owned();

        let mut first_text = None;
        for _ in 0..num_strings {
            let string_id = cursor.read_u32()?;
            if string_id != CSF_STRING && string_id != CSF_STRING_WITH_WAVE {
                return None;
            }

            let text_len = cursor.read_u32()? as usize;
            if text_len > (bytes.len() - cursor.offset) / 2 {
                return None;
            }
            let mut code_units = Vec::with_capacity(text_len);
            for _ in 0..text_len {
                code_units.push(!cursor.read_u16()?);
            }

            if first_text.is_none() {
                // C++ GameText.cpp:957 applies stripSpaces to the first string.
                strip_spaces(&mut code_units);
                first_text = Some(String::from_utf16_lossy(&code_units));
            }

            if string_id == CSF_STRING_WITH_WAVE {
                let wave_len = cursor.read_u32()? as usize;
                cursor.read_bytes(wave_len)?;
            }
        }

        if let Some(text) = first_text {
            entries.insert(label, text);
        }
    }

    Some((entries, cursor.offset))
}

#[cfg(test)]
mod csf_tests {
    use super::*;

    fn strip(text: &str) -> String {
        let mut units: Vec<u16> = text.encode_utf16().collect();
        strip_spaces(&mut units);
        String::from_utf16_lossy(&units)
    }

    #[test]
    fn strip_spaces_matches_cpp_runs_newlines_and_trim() {
        // Runs of spaces collapse to one.
        assert_eq!(strip("a   b"), "a b");
        // Leading/trailing spaces are dropped.
        assert_eq!(strip("  ab  "), "ab");
        // Spaces before and after newline/tab are dropped, the control
        // characters themselves survive.
        assert_eq!(strip("a \n b"), "a\nb");
        assert_eq!(strip("a \t  b"), "a\tb");
        // A newline resets the run so leading spaces after it are skipped.
        assert_eq!(strip("a\n   b"), "a\nb");
        // Non-space whitespace is not collapsed (only U+0020 is special).
        assert_eq!(strip("a\u{00a0}\u{00a0}b"), "a\u{00a0}\u{00a0}b");
        // Space-only input empties out.
        assert_eq!(strip("   "), "");
        // Trailing space after a newline is already gone.
        assert_eq!(strip("ab\n"), "ab\n");
    }

    fn synthetic_csf(count: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        for value in [CSF_ID, 3, count, count, 0, 0] {
            bytes.extend(value.to_le_bytes());
        }
        for n in 0..count {
            let label = format!("Test:{n}");
            bytes.extend(CSF_LABEL.to_le_bytes());
            bytes.extend(1u32.to_le_bytes());
            bytes.extend((label.len() as u32).to_le_bytes());
            bytes.extend(label.as_bytes());
            bytes.extend(CSF_STRING.to_le_bytes());
            bytes.extend(1u32.to_le_bytes());
            bytes.extend((!u16::from(b'A')).to_le_bytes());
        }
        bytes
    }

    fn synthetic_big(members: &[(&str, &[u8])]) -> Vec<u8> {
        let mut offset = 16
            + members
                .iter()
                .map(|(name, _)| 9 + name.len())
                .sum::<usize>();
        let size = offset + members.iter().map(|(_, data)| data.len()).sum::<usize>();
        let mut bytes = b"BIGF".to_vec();
        bytes.extend((size as u32).to_le_bytes());
        bytes.extend((members.len() as u32).to_be_bytes());
        bytes.extend((offset as u32).to_be_bytes());
        for (name, data) in members {
            bytes.extend((offset as u32).to_be_bytes());
            bytes.extend((data.len() as u32).to_be_bytes());
            bytes.extend(name.as_bytes());
            bytes.push(0);
            offset += data.len();
        }
        for (_, data) in members {
            bytes.extend_from_slice(data);
        }
        bytes
    }

    #[test]
    fn complete_big_reads_the_richest_indexed_csf_for_the_requested_language() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("EnglishZH.big");
        let first = synthetic_csf(513);
        let second = synthetic_csf(514);
        let other = synthetic_csf(515);
        fs::write(
            &path,
            synthetic_big(&[
                ("Data/English/generals.csf", &first),
                (r"DATA\ENGLISH\GENERALS.CSF", &second),
                ("Data/German/generals.csf", &other),
            ]),
        )
        .unwrap();
        let entries = load_archive_csf(&path, "Data/english/generals.csf").unwrap();
        assert_eq!(entries.len(), 514);
        assert_eq!(entries["Test:513"], "A");
    }

    #[test]
    fn recovery_does_not_replace_a_small_table_with_another_language() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("EnglishZH.big");
        let member = "Data/english/generals.csf";
        fs::write(
            &path,
            synthetic_big(&[
                (member, &synthetic_csf(1)),
                (r"DATA\GERMAN\GENERALS.CSF", &synthetic_csf(514)),
            ]),
        )
        .unwrap();
        assert_eq!(load_archive_csf(&path, member).unwrap().len(), 1);
        assert!(load_archive_csf(&path, "Data/french/generals.csf").is_none());
    }

    #[test]
    fn incomplete_or_invalid_big_entries_recover_the_full_table() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("EnglishZH.big");
        let member = "Data/english/generals.csf";
        let small = synthetic_csf(1);
        let large = synthetic_csf(513);
        let full = synthetic_csf(514);
        let mut unindexed = synthetic_big(&[(member, &large)]);
        unindexed.extend_from_slice(&full);
        let mut malformed = small.clone();
        malformed[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        for bytes in [
            unindexed,
            synthetic_big(&[(member, &[large.as_slice(), full.as_slice()].concat())]),
            synthetic_big(&[(member, &small), ("other", &full)]),
            synthetic_big(&[(member, &malformed), ("other", &full)]),
            synthetic_big(&[("other", &full)]),
        ] {
            fs::write(&path, bytes).unwrap();
            assert_eq!(load_archive_csf(&path, member).unwrap().len(), 514);
        }
    }

    #[test]
    fn csf_source_selection_keeps_the_complete_table() {
        crate::test_support::ensure_ambient_host();
        let small = HashMap::from([("GUI:Back".to_string(), "BACK".to_string())]);
        let full = HashMap::from([
            ("GUI:Back".to_string(), "BACK".to_string()),
            (
                "GUI:LimitSuperweapons".to_string(),
                "Limit Superweapons".to_string(),
            ),
        ]);
        assert_eq!(
            prefer_richer_csf(Some(small), Some(full.clone())),
            Some(full)
        );
    }

    #[test]
    fn csf_recovery_uses_only_the_active_language_archives() {
        crate::test_support::ensure_ambient_host();
        assert!(is_csf_archive_for_language("EnglishZH.big", "english"));
        assert!(is_csf_archive_for_language("W3DEnglishZH.big", "english"));
        assert!(!is_csf_archive_for_language("GermanZH.big", "english"));
        assert!(!is_csf_archive_for_language("EnglishZH.big", "german"));
        assert!(!is_csf_archive_for_language(
            "SpeechEnglishZH.big",
            "english"
        ));
    }

    #[test]
    fn recovered_zero_hour_csf_contains_missing_menu_labels() {
        crate::test_support::ensure_ambient_host();
        // The retail archive is optional for source-only builds. When it is
        // installed, verify the recovery source without mutating global text
        // state shared with other tests.
        let archive = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Main/assets/EnglishZH.big");
        if !archive.is_file() {
            return;
        }
        let entries = parse_csf_from_install_archives().expect("recover retail CSF");
        for key in ["GUI:Generals_Challenge", "GUI:LimitSuperweapons"] {
            assert!(
                entries.contains_key(key),
                "{key} must exist in the Zero Hour CSF"
            );
        }
    }

    #[test]
    fn csf_runtime_strings_include_shell_labels() {
        crate::test_support::ensure_ambient_host();
        // C++ FileSystem opens Data/<lang>/generals.csf from EnglishZH.big when
        // no loose extract exists. Prefer the loose path, then archive recovery.
        let entries = if let Some(path) = find_csf_path() {
            let bytes = fs::read(path).expect("read generals.csf");
            parse_csf_strings(&bytes).expect("parse generals.csf")
        } else if let Some(entries) = parse_csf_from_install_archives() {
            entries
        } else if let Some(entries) = load_csf_through_engine_filesystem() {
            entries
        } else {
            // Source-only / movie-less installs without language archives.
            return;
        };
        assert_eq!(entries.get("GUI:Back").map(String::as_str), Some("BACK"));
        assert_eq!(
            entries.get("GUI:SinglePlayer").map(String::as_str),
            Some("SOLO PLAY")
        );
    }

    #[test]
    fn missing_labels_use_cpp_missing_prefix() {
        crate::test_support::ensure_ambient_host();
        let (text, exists) = GameText::fetch_with_exists("DefinitelyNotARealLabel");
        assert!(!exists);
        assert_eq!(text, "MISSING: 'DefinitelyNotARealLabel'");
        let mut owned = GameText::default();
        let (text, exists) = owned.fetch_with_exists_owned("DefinitelyNotARealLabel");
        assert!(!exists);
        assert_eq!(text, "MISSING: 'DefinitelyNotARealLabel'");
        assert!(owned.get_strings_with_label_prefix("Definitely").is_empty());
    }

    #[test]
    fn republishes_client_labels_only_in_the_receiving_world() {
        let source = CommonServices::new();
        let replacement = CommonServices::in_application(std::sync::Arc::clone(&source.application));
        let unrelated = CommonServices::new();
        let mut text = GameText::default();
        text.csf_strings.insert("GUI:ControlBarMoneyDisplay".into(), "$%d".into());
        text.replace_map_strings("MAP:Title\n\"Lone Eagle\"\nEND\n");

        text.publish_legacy_language_strings_in(&source);
        text.publish_legacy_language_strings_in(&replacement);

        for owner in [&source, &replacement] {
            assert_eq!(
                Language::get_localized_string_in(owner, "GUI:ControlBarMoneyDisplay"),
                "$%d"
            );
            assert_eq!(Language::get_localized_string_in(owner, "MAP:Title"), "MAP:Title");
        }
        assert_eq!(
            Language::get_localized_string_in(&unrelated, "GUI:ControlBarMoneyDisplay"),
            "GUI:ControlBarMoneyDisplay"
        );
        assert_eq!(text.fetch_owned("MAP:Title"), "Lone Eagle");
    }

    #[test]
    fn two_clients_keep_their_own_map_strings() {
        // C++ loads map.str into TheGameText per map load (GameText.cpp
        // initMapStringFile). Two clients in one process each own a catalog:
        // the same label resolves to each one's map text, and resetting one
        // never clears the other.
        let directory = tempfile::tempdir().unwrap();
        let a = directory.path().join("a.str");
        let b = directory.path().join("b.str");
        std::fs::write(&a, "MAP:Name\n\"Alpha Valley\"\nEND\n").unwrap();
        std::fs::write(&b, "MAP:Name\n\"Bravo Ridge\"\nEND\nMAP:Only\n\"B\"\nEND\n").unwrap();
        let mut first = GameText::default();
        let mut second = GameText::default();
        first.init_map_string_file_owned(a.to_str().unwrap()).unwrap();
        second.init_map_string_file_owned(b.to_str().unwrap()).unwrap();
        assert_eq!(first.fetch_owned("MAP:Name"), "Alpha Valley");
        assert_eq!(second.fetch_owned("map:name"), "Bravo Ridge");
        assert_eq!(first.fetch_with_exists_owned("MAP:Only").1, false);
        assert_eq!(second.get_strings_with_label_prefix("MAP:"), vec!["MAP:Name", "MAP:Only"]);
        first.reset_owned();
        assert_eq!(first.fetch_with_exists_owned("MAP:Name").1, false);
        assert_eq!(second.fetch_owned("MAP:Name"), "Bravo Ridge");
    }

    #[test]
    fn map_strings_are_language_filtered() {
        get_language_filter()
            .write()
            .unwrap_or_else(|poison| poison.into_inner())
            .set_words_for_test(["badword"]);
        let mut text = GameText::default();
        text.replace_map_strings("MAP:Filtered\n\"badword safe\"\nEND\n");
        assert_eq!(text.fetch_owned("MAP:Filtered"), "******* safe");
    }

    #[test]
    fn multiline_map_string_whitespace_joins_to_single_spaces() {
        let mut text = GameText::default();
        text.replace_map_strings("MAP:Long\n\"alpha\n  beta\t\t gamma\n delta\"\nEND\n");
        assert_eq!(text.fetch_owned("MAP:Long"), "alpha beta gamma delta");

        text.replace_map_strings("MAP:Escaped\n\"alpha\\n beta\"\nEND\n");
        assert_eq!(text.fetch_owned("MAP:Escaped"), "alpha\nbeta");
    }
}
