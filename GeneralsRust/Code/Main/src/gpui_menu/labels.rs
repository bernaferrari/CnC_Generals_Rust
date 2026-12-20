//! Save-map titles and match clock labels shared by menu and HUD.
use super::*;

#[cfg(test)]
pub(super) fn save_map_label(map: &str) -> String {
    save_map_label_with_text(map, |_| String::new())
}

pub(crate) fn save_map_label_with_text(map: &str, fetch: impl Fn(&str) -> String) -> String {
    let file = map.rsplit(['/', '\\']).next().unwrap_or_default();
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
    // Campaign.ini uses MD_USA01 .. MD_CHI05. Keep custom map names
    // intact, even if their prefixes look like retail campaign identifiers.
    let id = stem.to_ascii_uppercase();
    if let [b'M', b'D', b'_', _, _, _, b'0', mission @ b'1'..=b'5'] = id.as_bytes()
        && let Some(side) = match &id.as_bytes()[3..6] {
            b"USA" => Some("USA"),
            b"GLA" => Some("GLA"),
            b"CHI" => Some("China"),
            _ => None,
        }
    {
        // Some retail titles have the location on the first line and
        // the quoted operation name on the second. Cards have one line.
        // The shipped CSF uses several generations of mission identifiers.
        // Preserve a map-local title override before trying the retail alias.
        // GLA01 has two conflicting unused Intro_Title strings, so retain its
        // numbered fallback unless the map provides a title.
        let alias = match id.as_str() {
            "MD_USA02" => Some("MAP:USAX02MissionStart"),
            "MD_USA03" => Some("MAP:USA03xOpenAlt"),
            "MD_USA04" => Some("MAP:MD-USA04_LOCALE"),
            "MD_USA05" => Some("MAP:MD_USA06Open"),
            "MD_GLA02" => Some("MDGLA02:TITLE"),
            "MD_GLA03" => Some("MDGLA03:Title-01"),
            "MD_GLA05" => Some("MD_GLA05-MilitaryBriefing:String_30"),
            "MD_CHI01" => Some("MAP:CHI01xOpen"),
            "MD_CHI02" => Some("MAP:CHI02xOpen"),
            "MD_CHI03" => Some("MAP:MD_CHI03-Title-01"),
            "MD_CHI04" => Some("MAP:MD_CHI04Open"),
            "MD_CHI05" => Some("MAP:MD-CHI05_LOCALE"),
            _ => None,
        };
        let primary = format!("MAP:{id}Title");
        for key in std::iter::once(primary.as_str()).chain(alias) {
            let title = fetch(key);
            if !title.trim_start().starts_with("MISSING:") && !title.trim().eq_ignore_ascii_case(key)
                && let Some(name) = title.lines().rev().map(str::trim).find(|line| !line.is_empty())
            {
                return name.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')).unwrap_or(name).to_owned();
            }
        }
        let campaign = fetch(&format!("CAMPAIGN:{side}"));
        let label = campaign.trim();
        let label = if label.is_empty() || label.starts_with("MISSING:") { side } else { label };
        return format!("{label} · Mission {}", mission - b'0');
    }
    stem.split_whitespace().filter_map(|word| {
        let mut chars = word.chars();
        Some(chars.next()?.to_uppercase().chain(chars).collect::<String>())
    }).collect::<Vec<_>>().join(" ")
}

pub(crate) fn match_clock(seconds: u32) -> String {
    let hours = seconds / 3600;
    let minutes = seconds / 60 % 60;
    let seconds = seconds % 60;
    if hours == 0 {
        format!("{minutes:02}:{seconds:02}")
    } else {
        format!("{hours}:{minutes:02}:{seconds:02}")
    }
}
