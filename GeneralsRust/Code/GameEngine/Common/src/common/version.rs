////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

// FILE: version.rs //////////////////////////////////////////////////////
// Generals version number class
// Author: Matthew D. Campbell, November 2001

use parking_lot::{RwLock, RwLockReadGuard, RwLockWriteGuard};

/// The Version class formats the version number into integer and string
/// values for different parts of the game.
#[derive(Debug, Clone)]
pub struct Version {
    major: i32,
    minor: i32,
    #[cfg(any(feature = "debug", feature = "internal"))]
    build_num: i32,
    #[cfg(any(feature = "debug", feature = "internal"))]
    local_build_num: i32,
    #[cfg(any(feature = "debug", feature = "internal"))]
    build_user: String,
    build_time: String,
    build_date: String,
    show_full_version: bool,
}

impl Default for Version {
    fn default() -> Self {
        Self::new()
    }
}

impl Version {
    /// Create a new Version instance
    pub fn new() -> Self {
        Self {
            major: 1,
            minor: 0,
            #[cfg(any(feature = "debug", feature = "internal"))]
            build_num: 0,
            #[cfg(any(feature = "debug", feature = "internal"))]
            local_build_num: 0,
            #[cfg(any(feature = "debug", feature = "internal"))]
            build_user: "somebody".to_string(),
            build_time: String::new(),
            build_date: String::new(),
            show_full_version: cfg!(any(feature = "debug", feature = "internal")),
        }
    }

    /// Return a 4-byte integer suitable for network protocols
    pub fn get_version_number(&self) -> u32 {
        ((self.major as u32) << 16) | (self.minor as u32)
    }

    /// Return a human-readable version number as Unicode string
    pub fn get_unicode_version(&self) -> String {
        #[allow(unused_mut)]
        let mut version = self.get_base_unicode_version();

        #[cfg(feature = "debug")]
        {
            version.push_str(" Debug");
        }

        #[cfg(feature = "internal")]
        {
            version.push_str(" Internal");
        }

        version
    }

    /// Get base Unicode version (without debug/internal suffix)
    fn get_base_unicode_version(&self) -> String {
        #[cfg(any(feature = "debug", feature = "internal"))]
        {
            if self.local_build_num == 0 {
                // Would use TheGameText->fetch("Version:Format3") in real implementation
                format!("{}.{}.{}", self.major, self.minor, self.build_num)
            } else {
                // Would use TheGameText->fetch("Version:Format4") in real implementation
                format!(
                    "{}.{}.{}.{}{}{}",
                    self.major,
                    self.minor,
                    self.build_num,
                    self.local_build_num,
                    self.build_user.chars().nth(0).unwrap_or(' '),
                    self.build_user.chars().nth(1).unwrap_or(' ')
                )
            }
        }
        #[cfg(not(any(feature = "debug", feature = "internal")))]
        {
            // Would use TheGameText->fetch("Version:Format2") in real implementation
            format!("{}.{}", self.major, self.minor)
        }
    }

    /// Return a formatted date/time string for build time (Unicode)
    pub fn get_unicode_build_time(&self) -> String {
        // Would use TheGameText->fetch("Version:BuildTime") in real implementation
        format!("Built: {} {}", self.build_date, self.build_time)
    }

    /// Check if full version should be shown
    pub fn show_full_version(&self) -> bool {
        self.show_full_version
    }

    /// Set whether full version should be shown
    pub fn set_show_full_version(&mut self, val: bool) {
        self.show_full_version = val;
    }

    /// Get build time
    pub fn get_build_time(&self) -> &str {
        &self.build_time
    }

}

fn version_lock() -> std::sync::Arc<RwLock<Version>> {
    let services = crate::common::common_services::common_services();
    let mut slot = services.system.version.lock();
    std::sync::Arc::clone(
        slot.get_or_insert_with(|| std::sync::Arc::new(RwLock::new(Version::new()))),
    )
}

/// Get read access to the global version instance.
pub fn get_version() -> crate::common::owned_lock::OwnedReadGuard<Version> {
    version_lock().read_arc()
}

/// Get mutable access to the global version instance.
pub fn get_version_mut() -> crate::common::owned_lock::OwnedWriteGuard<Version> {
    version_lock().write_arc()
}

#[cfg(test)]
mod tests {
    use super::*;

}
