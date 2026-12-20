//! Upgrade Mask System.

pub use game_engine::common::system::upgrade::UpgradeMask;

/// C++ `TheUpgradeCenter->findUpgrade(name)->getUpgradeMask()` on the active world's center.
pub fn upgrade_mask_for_name(name: &str) -> UpgradeMask {
    let center = super::center::get_upgrade_center();
    let center = crate::read_or_recover(&center);
    match center.mask_for_name(name) {
        Some(mask) => mask,
        None => {
            if !name.is_empty() && !name.eq_ignore_ascii_case("None") {
                log::debug!("upgrade_mask_for_name: '{name}' is not an Upgrade");
            }
            UpgradeMask::none()
        }
    }
}
