//! Local menu preference files share their key/value and username format.
//! Paths and validation of individual game options belong to each menu.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs::{File, create_dir_all};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;

const USER_NAME_KEY: &str = "UserName";

pub(super) fn read(path: &Path) -> HashMap<String, String> {
    let mut data = HashMap::new();
    let Ok(file) = File::open(path) else {
        return data;
    };
    for line in BufReader::new(file).lines() {
        if let Ok(line) = line
            && let Some((key, value)) = line.split_once('=')
        {
            data.insert(key.trim().to_owned(), value.trim().to_owned());
        }
    }
    data
}

pub(super) fn write(path: &Path, data: &HashMap<String, String>) {
    if let Some(parent) = path.parent() {
        let _ = create_dir_all(parent);
    }
    if let Ok(mut file) = File::create(path) {
        for (key, value) in data {
            let _ = writeln!(file, "{key}={value}");
        }
    }
}

pub(super) fn user_name(data: &HashMap<String, String>) -> String {
    let stored = data
        .get(USER_NAME_KEY)
        .map(|value| decode(value))
        .unwrap_or_default();
    let trimmed = stored.trim();
    if trimmed.is_empty() {
        get_machine_name()
    } else {
        trimmed.to_owned()
    }
}

pub(super) fn set_user_name(data: &mut HashMap<String, String>, name: &str) {
    data.insert(USER_NAME_KEY.to_owned(), encode(name));
}

fn get_machine_name() -> String {
    if let Ok(name) = std::env::var("COMPUTERNAME") {
        return name;
    }
    if let Ok(name) = std::env::var("HOSTNAME") {
        return name;
    }
    if let Ok(name) = std::env::var("USER") {
        return name;
    }
    "Player".to_string()
}

// These files escape UTF-8 bytes as =XX. The Common quoted-printable helper
// escapes UTF-16 as _XX and would misread existing local preference files.
fn encode(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || byte == b' ' {
            output.push(byte as char);
        } else {
            let _ = write!(output, "={byte:02X}");
        }
    }
    output
}

pub(super) fn decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut idx = 0;
    while idx < bytes.len() {
        if bytes[idx] == b'='
            && let Some(hex) = bytes.get(idx + 1..idx + 3)
            && let Ok(hex) = std::str::from_utf8(hex)
            && let Ok(decoded) = u8::from_str_radix(hex, 16)
        {
            output.push(decoded);
            idx += 3;
        } else {
            output.push(bytes[idx]);
            idx += 1;
        }
    }
    String::from_utf8_lossy(&output).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_preferences_preserve_local_username_escaping_and_malformed_input() {
        let name = "Unit 1 = José_🎮";
        let encoded = "Unit 1 =3D Jos=C3=A9=5F=F0=9F=8E=AE";
        assert_eq!(encode(name), encoded);
        assert_eq!(decode(encoded), name);
        assert_eq!(decode("A=3dB=zz="), "A=B=zz=");
        assert_eq!(decode("literal_20name"), "literal_20name");
    }

    #[test]
    fn menu_preferences_round_trip_unknown_keys_and_keep_the_last_value() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("menu.ini");
        assert!(read(&path).is_empty());
        std::fs::write(&path, "Color=4\n Unknown = A=B \nnoise\nColor=2\n").unwrap();
        let mut data = read(&path);
        assert_eq!(data["Color"], "2");
        assert_eq!(data["Unknown"], "A=B");
        set_user_name(&mut data, "  Player=ü  ");
        write(&path, &data);
        assert_eq!(user_name(&read(&path)), "Player=ü");
        assert_eq!(read(&path)["Unknown"], "A=B");
    }
}
