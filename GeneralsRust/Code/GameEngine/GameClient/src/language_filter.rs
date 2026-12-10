//! Language filter for chat/input text (ported from `LanguageFilter.cpp`).

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use crate::system::SubsystemInterface;

const LANGUAGE_XOR_KEY: u16 = 0x5555;
const BAD_WORD_FILE_NAME: &str = "langdata.dat";

const SEPARATORS: &[char] = &[
    ' ', ';', ',', '.', '!', '?', ':', '=', '\\', '/', '>', '<', '`', '~', '(', ')', '&', '^', '%',
    '#', '\n', '\t',
];

const IGNORED_CHARS: &[char] = &['-', '_', '*', '\'', '"'];

pub struct LanguageFilter {
    word_list: HashSet<String>,
}

impl Default for LanguageFilter {
    fn default() -> Self {
        Self::new()
    }
}

impl LanguageFilter {
    pub fn new() -> Self {
        Self {
            word_list: HashSet::new(),
        }
    }

    pub fn init(&mut self) {
        self.word_list.clear();
        let Some(bytes) = load_bad_word_bytes() else {
            return;
        };

        let mut idx = 0;
        while let Some((word, next)) = read_word(&bytes, idx) {
            idx = next;
            if word.is_empty() {
                continue;
            }
            let decoded = decode_word(&word);
            let cleaned = un_haxor(&decoded);
            if !cleaned.is_empty() {
                self.word_list.insert(cleaned);
            }
        }
    }

    pub fn reset(&mut self) {
        self.init();
    }

    pub fn update(&mut self) {
        self.init();
    }

    pub fn filter_line(&self, line: &mut String) {
        if line.is_empty() {
            return;
        }

        let mut buffer: Vec<char> = line.chars().collect();
        let tokens = tokenize(line);

        for token in tokens {
            if token.is_empty() {
                continue;
            }
            let cleaned = un_haxor(&token);
            if self.word_list.contains(&cleaned) {
                if let Some(pos) = find_subslice(&buffer, &token.chars().collect::<Vec<_>>()) {
                    for i in 0..token.chars().count() {
                        if let Some(ch) = buffer.get_mut(pos + i) {
                            *ch = '*';
                        }
                    }
                }
            }
        }

        *line = buffer.into_iter().collect();
    }

    #[cfg(any(test, feature = "internal"))]
    pub fn set_words_for_test<I, S>(&mut self, words: I)
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        self.word_list.clear();
        for word in words {
            let cleaned = un_haxor(word.as_ref());
            if !cleaned.is_empty() {
                self.word_list.insert(cleaned);
            }
        }
    }
}

impl SubsystemInterface for LanguageFilter {
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.init();
        Ok(())
    }

    fn reset(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.reset();
        Ok(())
    }

    fn update(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.update();
        Ok(())
    }
}

#[cfg(test)]
thread_local! {
    static TEST_LANGUAGE_FILTER: std::cell::RefCell<Option<Arc<RwLock<LanguageFilter>>>> =
        const { std::cell::RefCell::new(None) };
}

fn language_filter_handle() -> Arc<RwLock<LanguageFilter>> {
    #[cfg(test)]
    {
        return TEST_LANGUAGE_FILTER.with(|slot| {
            slot.borrow_mut()
                .get_or_insert_with(|| Arc::new(RwLock::new(LanguageFilter::new())))
                .clone()
        });
    }
    #[cfg(not(test))]
    {
        // C++ LanguageFilter.cpp:14, 27-53 (GameClient.cpp:395-398): store one
        // initialized LanguageFilter per application instance via CommonServices
        // so langdata.dat is loaded once rather than re-read on every call.
        if let Some(services) = game_engine::common::common_services::try_common_services() {
            return services.application.extension(|| {
                let mut filter = LanguageFilter::new();
                filter.init();
                RwLock::new(filter)
            });
        }
        let mut filter = LanguageFilter::new();
        filter.init();
        Arc::new(RwLock::new(filter))
    }
}

pub fn get_language_filter() -> Arc<RwLock<LanguageFilter>> {
    language_filter_handle()
}

/// C++ LanguageFilter.cpp:27-53: read `langdata.dat` through the engine
/// FileSystem (searching local directories AND BIG archives) before falling
/// back to loose disk paths.
fn load_bad_word_bytes() -> Option<Vec<u8>> {
    if let Some(services) = game_engine::common::common_services::try_common_services() {
        if let Ok(mut fs_guard) = services.application.file_system.lock() {
            for candidate in [
                BAD_WORD_FILE_NAME,
                "Data\\English\\langdata.dat",
                "Data/English/langdata.dat",
                "Data\\langdata.dat",
                "Data/langdata.dat",
            ] {
                if let Some(mut file) = fs_guard.open_file(
                    candidate,
                    game_engine::common::system::file::FileAccess::READ
                        .combine(game_engine::common::system::file::FileAccess::BINARY),
                ) {
                    let mut bytes = Vec::new();
                    let mut buf = [0u8; 4096];
                    loop {
                        match file.read(&mut buf) {
                            Ok(0) => break,
                            Ok(n) => bytes.extend_from_slice(&buf[..n]),
                            Err(_) => {
                                bytes.clear();
                                break;
                            }
                        }
                    }
                    if !bytes.is_empty() {
                        return Some(bytes);
                    }
                }
            }
        }
    }
    let path = locate_bad_word_file()?;
    fs::read(path).ok()
}

fn locate_bad_word_file() -> Option<PathBuf> {
    let candidates = [
        PathBuf::from(BAD_WORD_FILE_NAME),
        PathBuf::from("Data").join(BAD_WORD_FILE_NAME),
        PathBuf::from("Data").join("English").join(BAD_WORD_FILE_NAME),
        PathBuf::from("windows_game")
            .join("Command & Conquer Generals Zero Hour")
            .join(BAD_WORD_FILE_NAME),
        PathBuf::from("windows_game")
            .join("Command & Conquer Generals Zero Hour")
            .join("Data")
            .join("English")
            .join(BAD_WORD_FILE_NAME),
    ];
    for path in candidates {
        if path.exists() {
            return Some(path);
        }
    }
    None
}

fn read_word(bytes: &[u8], start: usize) -> Option<(Vec<u16>, usize)> {
    let mut idx = start;
    let mut out = Vec::new();
    while idx + 1 < bytes.len() {
        let value = u16::from_le_bytes([bytes[idx], bytes[idx + 1]]);
        idx += 2;
        if value == 0x20 {
            break;
        }
        out.push(value);
    }
    if out.is_empty() && idx >= bytes.len() {
        return None;
    }
    Some((out, idx))
}

fn decode_word(word: &[u16]) -> String {
    let decoded: Vec<u16> = word.iter().map(|c| c ^ LANGUAGE_XOR_KEY).collect();
    String::from_utf16_lossy(&decoded)
}

fn un_haxor(word: &str) -> String {
    let mut result = String::new();
    let mut chars = word.chars().peekable();
    while let Some(c) = chars.next() {
        let lower = c.to_ascii_lowercase();
        let mapped = match lower {
            'p' => {
                if let Some('h') = chars.peek().map(|c| c.to_ascii_lowercase()) {
                    chars.next();
                    'f'
                } else {
                    c
                }
            }
            '1' => 'l',
            '3' => 'e',
            '4' => 'a',
            '5' => 's',
            '6' => 'b',
            '7' => 't',
            '0' => 'o',
            '@' => 'a',
            '$' => 's',
            '+' => 't',
            _ => {
                if IGNORED_CHARS.contains(&c) {
                    continue;
                }
                c
            }
        };
        result.push(mapped);
    }
    result
}

fn tokenize(line: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    for ch in line.chars() {
        if SEPARATORS.contains(&ch) {
            if !current.is_empty() {
                tokens.push(current.clone());
                current.clear();
            }
        } else {
            current.push(ch);
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn find_subslice(haystack: &[char], needle: &[char]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_word_matching_is_case_sensitive() {
        let mut filter = LanguageFilter::new();
        filter.set_words_for_test(["BadWord"]);

        let mut exact = String::from("BadWord");
        filter.filter_line(&mut exact);
        assert_eq!(exact, "*******");

        let mut lowercase = String::from("badword");
        filter.filter_line(&mut lowercase);
        assert_eq!(lowercase, "badword");
    }
}
