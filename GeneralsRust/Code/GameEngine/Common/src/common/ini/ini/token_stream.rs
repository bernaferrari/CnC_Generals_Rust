//! Instance token-stream cursor and `parse_next_*` methods on `INI`.

use super::{INI, INIError, INIResult};

impl INI {
    /// Read one CommandMap or FX field. Empty lines have no field and
    /// End closes the current block even when its spelling is mixed case.
    pub fn read_block_field(&mut self) -> INIResult<Option<(String, Vec<String>)>> {
        self.read_line()?;
        if self.is_eof() {
            return Err(INIError::EndOfFile);
        }
        let tokens = self.get_line_tokens();
        let Some(key) = tokens.first() else {
            return Ok(None);
        };
        if key.eq_ignore_ascii_case("End") {
            return Ok(Some((String::from("End"), Vec::new())));
        }
        let values: Vec<String> = tokens
            .iter()
            .skip(1)
            .filter(|token| **token != "=")
            .map(|token| (*token).to_string())
            .collect();
        Ok(Some((key.to_string(), values)))
    }

    /// Get next token from the current line, advancing the internal position.
    ///
    /// C++ Reference: `INI::getNextToken()` (INI.cpp line 1535-1542)
    /// Uses `strtok(NULL, seps)` which is stateful — each call advances past
    /// the previously returned token. This Rust implementation mirrors that
    /// behavior by tracking `buffer_token_offset`.
    ///
    /// Returns `Err(INIError::InvalidData)` if no more tokens are available,
    /// matching the C++ throw behavior.
    pub fn get_next_token(&mut self) -> INIResult<String> {
        self.get_next_token_with_seps(self.seps)
            .ok_or(INIError::InvalidData)
    }

    /// Get next token or None if no more tokens available.
    /// C++ Reference: `INI::getNextTokenOrNull()` (INI.cpp line 1545-1550)
    pub fn get_next_token_or_null(&mut self) -> Option<String> {
        self.get_next_token_with_seps(self.seps)
    }

    /// Internal: advance through buffer from `buffer_token_offset` using the
    /// given separator set, returning the next token and updating position.
    pub(super) fn get_next_token_with_seps(&mut self, seps: &str) -> Option<String> {
        let bytes = self.buffer.as_bytes();
        let len = bytes.len();
        let mut pos = self.buffer_token_offset;

        // Skip leading separators (strtok behavior)
        while pos < len && seps.contains(bytes[pos] as char) {
            pos += 1;
        }

        if pos >= len {
            self.buffer_token_offset = len;
            return None;
        }

        // Find end of token
        let start = pos;
        while pos < len && !seps.contains(bytes[pos] as char) {
            pos += 1;
        }

        self.buffer_token_offset = pos;
        Some(self.buffer[start..pos].to_string())
    }

    /// Return all tokens in the current line.
    pub fn get_line_tokens(&self) -> Vec<&str> {
        self.buffer.split_whitespace().collect()
    }

    /// Read the next line and return the field name (first token).
    ///
    /// Used by field-based INI parsers that iterate over `Field = Value` lines
    /// inside a block. Returns `None` on EOF or when an `End` token is reached.
    ///
    /// C++ Reference: the common pattern in C++ particle system and similar
    /// parsers that loop over fields within a named block.
    pub fn get_next_field(&mut self) -> Option<String> {
        loop {
            if self.end_of_file {
                return None;
            }
            // Read the next line
            if self.read_line().is_err() {
                return None;
            }
            if self.end_of_file {
                return None;
            }
            let trimmed = self.buffer.trim();
            // Skip empty lines and comments
            if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with("//") {
                continue;
            }
            // Check for End block token
            let first = trimmed.split_whitespace().next().unwrap_or("");
            if first.eq_ignore_ascii_case("end") {
                return None;
            }
            return Some(first.to_string());
        }
    }

    /// Get the value portion of the current `Field = Value` line.
    ///
    /// After `get_next_field()` positions the cursor on a line like
    /// `Shader = ADDITIVE`, this returns everything after the `=` sign,
    /// trimmed. The `_field_name` parameter is accepted for API parity
    /// with C++ but the value is extracted from the current buffer line.
    ///
    /// C++ Reference: `INI::getFieldValue()` in field-parse table usage.
    pub fn get_field_value(&mut self, _field_name: &str) -> INIResult<String> {
        // Find '=' and return everything after it, trimmed
        if let Some(eq_pos) = self.buffer.find('=') {
            let value = self.buffer[eq_pos + 1..].trim();
            if value.is_empty() {
                Err(INIError::InvalidValue)
            } else {
                Ok(value.to_string())
            }
        } else {
            // Some INI fields use space-separated tokens without '='
            // Fall back to second token
            let mut tokens = self.buffer.split_whitespace();
            tokens.next(); // skip field name
            tokens
                .next()
                .map(|s| s.to_string())
                .ok_or(INIError::InvalidValue)
        }
    }

    /// Check whether the INI stream has reached end-of-file.
    pub fn is_end_of_file(&self) -> bool {
        self.end_of_file
    }

    /// Get a reference to the current line buffer (already trimmed, comments removed).
    pub fn get_buffer(&self) -> &str {
        &self.buffer
    }

    /// Parse coordinate from tokens in the line
    pub fn parse_coord3d(&mut self) -> INIResult<(f32, f32, f32)> {
        let tokens: Vec<&str> = self.buffer.split_whitespace().collect();
        Self::parse_coord_3d(&tokens)
    }

    /// Parse boolean from next token
    pub fn parse_next_bool(&mut self) -> INIResult<bool> {
        let token = self.get_next_token()?;
        Self::parse_bool(&token)
    }

    /// Parse integer from next token
    pub fn parse_next_int(&mut self) -> INIResult<i32> {
        let token = self.get_next_token()?;
        Self::parse_int(&token)
    }

    /// Parse flags from tokens with flag list
    pub fn parse_flags_with_list(&mut self, flag_list: &[&str]) -> INIResult<u32> {
        let tokens: Vec<&str> = self.buffer.split_whitespace().collect();
        Self::parse_bit_string_32(&tokens, flag_list)
    }

    /// Parse color value as integer
    pub fn parse_color_int(&mut self) -> INIResult<u32> {
        let token = self.get_next_token()?;
        token.parse().map_err(|_| INIError::InvalidData)
    }

    /// Parse quoted ASCII string
    pub fn parse_quoted_ascii_string(&mut self) -> INIResult<String> {
        let token = self.get_next_token()?;
        Self::parse_ascii_string(&token)
    }

    /// Get the next sub-token in "Tag:Value" format.
    ///
    /// This is called when the next thing you expect is something like:
    ///   `Tag:value`
    ///
    /// Pass "Tag" (without the colon) for `expected`, and you will have the
    /// 'value' token returned.
    ///
    /// If "Tag" is not the next token, an error is returned.
    /// Matches C++ INI::getSubToken
    pub fn get_next_sub_token(&mut self, expected: &str) -> INIResult<String> {
        let token = self.get_next_token()?;

        let (tag, value) = token.split_once(':').ok_or(INIError::InvalidData)?;

        if !tag.eq_ignore_ascii_case(expected) {
            return Err(INIError::InvalidData);
        }

        Ok(value.to_string())
    }

    /// Parse a string label and translate it using the localization system.
    ///
    /// This fetches the localized text for the given label key and returns it.
    /// If the translation is empty or the key is not found, an error is returned.
    ///
    /// C++ equivalent: `INI::parseAndTranslateLabel`
    pub fn parse_and_translate_label(&mut self) -> INIResult<String> {
        let token = self.get_next_token()?;

        // Translate using GameText (if available) or return the key itself
        let translated = Self::translate_label(&token)?;

        Ok(translated)
    }

    /// Scan a real value from a sub-token (helper for coordinate parsing)
    pub fn scan_real_from_sub_token(&mut self, expected: &str) -> INIResult<f32> {
        let token = self.get_next_sub_token(expected)?;
        Self::parse_real(&token)
    }

    /// Scan an int value from a sub-token (helper for coordinate parsing)
    pub fn scan_int_from_sub_token(&mut self, expected: &str) -> INIResult<i32> {
        let token = self.get_next_sub_token(expected)?;
        Self::parse_int(&token)
    }
}
