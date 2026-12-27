//! LAN preference storage (Network.ini).

use super::menu_preferences;
use std::collections::HashMap;
use std::path::PathBuf;

const NUM_REMOTE_IPS_KEY: &str = "NumRemoteIPs";

#[derive(Debug, Default)]
pub struct LanPreferences {
    data: HashMap<String, String>,
}

impl LanPreferences {
    pub fn new() -> Self {
        Self {
            data: menu_preferences::read(&preferences_file()),
        }
    }

    pub fn write(&self) {
        menu_preferences::write(&preferences_file(), &self.data);
    }

    pub fn get_user_name(&self) -> String {
        menu_preferences::user_name(&self.data)
    }

    pub fn set_user_name(&mut self, value: String) {
        menu_preferences::set_user_name(&mut self.data, &value);
    }

    pub fn get_num_remote_ips(&self) -> i32 {
        self.data
            .get(NUM_REMOTE_IPS_KEY)
            .and_then(|value| value.parse::<i32>().ok())
            .unwrap_or(0)
    }

    pub fn set_num_remote_ips(&mut self, value: i32) {
        self.data
            .insert(NUM_REMOTE_IPS_KEY.to_string(), value.to_string());
    }

    pub fn get_remote_ip_entry(&self, index: i32) -> String {
        let key = format!("RemoteIP{}", index);
        if let Some(entry) = self.data.get(&key) {
            if let Some((ip, desc)) = entry.split_once(':') {
                if !desc.is_empty() {
                    return format!("{}({})", ip, menu_preferences::decode(desc));
                }
                return ip.to_string();
            }
            return entry.clone();
        }
        String::new()
    }

    pub fn set_remote_ip_entry(&mut self, index: i32, value: String) {
        let key = format!("RemoteIP{}", index);
        self.data.insert(key, value);
    }

    // C++ Menus/LanLobbyMenu.cpp:83-243 LANPreferences keys.
    pub fn get_preferred_color(&self) -> i32 {
        self.data
            .get("Color")
            .and_then(|v| v.parse::<i32>().ok())
            .unwrap_or(-1)
    }

    pub fn set_preferred_color(&mut self, color: i32) {
        self.data.insert("Color".to_string(), color.to_string());
    }

    pub fn get_preferred_faction(&self) -> i32 {
        self.data
            .get("PlayerTemplate")
            .and_then(|v| v.parse::<i32>().ok())
            .unwrap_or(-2)
    }

    pub fn set_preferred_faction(&mut self, template: i32) {
        self.data
            .insert("PlayerTemplate".to_string(), template.to_string());
    }

    pub fn get_preferred_map(&self) -> Option<String> {
        self.data
            .get("Map")
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    }

    pub fn set_preferred_map(&mut self, map: String) {
        self.data.insert("Map".to_string(), map);
    }

    pub fn get_starting_cash(&self) -> Option<u32> {
        self.data.get("StartingCash").and_then(|v| v.parse::<u32>().ok())
    }

    pub fn set_starting_cash(&mut self, cash: u32) {
        self.data
            .insert("StartingCash".to_string(), cash.to_string());
    }

    pub fn get_superweapon_restricted(&self) -> bool {
        self.data
            .get("SuperweaponRestrict")
            .map(|v| v.eq_ignore_ascii_case("yes") || v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false)
    }

    pub fn set_superweapon_restricted(&mut self, restricted: bool) {
        self.data.insert(
            "SuperweaponRestrict".to_string(),
            if restricted { "yes" } else { "no" }.to_string(),
        );
    }
}

fn preferences_file() -> PathBuf {
    let mut path = if let Some(home) = std::env::var_os("HOME") {
        PathBuf::from(home)
    } else if let Some(appdata) = std::env::var_os("APPDATA") {
        PathBuf::from(appdata)
    } else {
        PathBuf::from(".")
    };
    path.push(".generals");
    path.push("Network.ini");
    path
}
