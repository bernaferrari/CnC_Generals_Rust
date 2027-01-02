//! Wave 973: presentation residual for host message-stream translators.
//!
//! When OBJECT_REGISTRY is empty, translators answer relationship/kind/mine
//! queries from the stamped unit catalog residual instead of dual-world factory
//! objects. playable_claim stays false.

use std::sync::RwLock;

/// Thin catalog entry for translator residual queries.
#[derive(Debug, Clone)]
pub struct TranslatorCatalogEntry {
    pub object_id: u32,
    /// Wave 976: template residual for host drawable template resolve.
    pub template_name: String,
    pub team_name: String,
    pub selectable: bool,
    pub kind_names: std::sync::Arc<Vec<String>>,
    pub special_power_ready: bool,
    /// Exact parsed SpecialPower module states keyed by canonical template name.
    pub special_power_module_states: Vec<generals_presentation::SpecialPowerModulePresentationState>,
    /// Wave 974: world position residual for host context pick.
    pub position: [f32; 3],
    /// Wave 1024: yaw residual for dual-world drawable pose peel.
    pub orientation: f32,
    /// Wave 1026: disabled residual for dual-world command availability.
    pub disabled: bool,
    /// Wave 1028: under-construction residual.
    pub under_construction: bool,
    /// Wave 1028: construction percent residual [0,1].
    pub construction_percent: f32,
    /// Wave 1030: garrison capacity residual.
    pub max_garrison: u16,
    /// Wave 1030: occupant count residual.
    pub occupant_count: u16,
    /// C++ `getRappellerCount`: contained occupants with `KINDOF_CAN_RAPPEL`.
    pub rappeller_count: u16,
    /// Wave 1031: OCL timer residual seconds.
    pub ocl_timer_seconds: u32,
    /// Wave 1033: sold residual.
    pub sold: bool,
    /// C++ OBJECT_STATUS_SCRIPT_UNSELLABLE residual.
    pub script_unsellable: bool,
    /// Wave 1034: unselectable residual.
    pub unselectable: bool,
    /// Wave 1035: destroyed residual.
    pub destroyed: bool,
    /// Wave 1035: masked residual.
    pub masked: bool,
    /// Wave 1036: effectively stealthed residual.
    pub effectively_stealthed: bool,
    /// Wave 1041: disguised residual for dual portrait/template peel.
    pub disguised: bool,
    /// Wave 1041: apparent template while disguised (non-allied viewers).
    pub disguise_as_template: Option<String>,
    /// Wave 1041: apparent team while disguised (non-allied viewers).
    pub disguise_as_team: Option<String>,
    /// Wave 979: airborne residual for host plane-camera lock cycle.
    pub airborne_target: bool,
    /// Wave 981: FOW residual for host translators / command hints.
    pub shroud_status: u8,
    /// Wave 982: slaver residual for IgnoredInGui host mouseover.
    pub slaver_object_id: Option<u32>,
    /// Wave 1011: health residual.
    pub health_current: f32,
    /// Wave 1011: max health residual.
    pub health_maximum: f32,
    /// Wave 1012: veterancy chevron residual.
    pub veterancy_overlay: Option<String>,
    /// Wave 1013: head production progress residual (0..1).
    pub production_progress: Option<f32>,
    /// Wave 1013: head production template residual.
    pub production_template: Option<String>,
    /// Wave 1013: production paused residual.
    pub production_paused: bool,
    /// Wave 1015: effective command-set name residual.
    pub command_set_name: String,
    /// Wave 1055: host control-group residual (0..9, -1 = none).
    pub hotkey_group: i8,
    /// Live host beacon Drawable caption residual for EditBeaconText.
    pub caption: String,
}

#[derive(Debug, Clone, Default)]
pub struct TranslatorPresentationResidual {
    pub local_team_name: String,
    pub catalog: Vec<TranslatorCatalogEntry>,
}

#[cfg(test)]
thread_local! {
    static TEST_RESIDUAL: std::cell::RefCell<
        Option<std::sync::Arc<RwLock<TranslatorPresentationResidual>>>,
    > = const { std::cell::RefCell::new(None) };
}

fn residual_handle() -> std::sync::Arc<RwLock<TranslatorPresentationResidual>> {
    #[cfg(test)]
    {
        return TEST_RESIDUAL.with(|slot| {
            slot.borrow_mut()
                .get_or_insert_with(|| {
                    std::sync::Arc::new(RwLock::new(TranslatorPresentationResidual::default()))
                })
                .clone()
        });
    }
    #[cfg(not(test))]
    {
        std::sync::Arc::new(RwLock::new(TranslatorPresentationResidual::default()))
    }
}

/// Stamp host presentation residual used by message-stream translators.
#[cfg(test)]
pub fn set_translator_presentation_residual(
    local_team_name: impl Into<String>,
    catalog: Vec<TranslatorCatalogEntry>,
) {
    let residual = residual_handle();
    if let Ok(mut guard) = residual.write() {
        guard.local_team_name = local_team_name.into();
        guard.catalog = catalog;
    }
}

pub fn translator_local_team_name() -> String {
    residual_handle()
        .read()
        .ok()
        .map(|g| g.local_team_name.clone())
        .unwrap_or_default()
}

pub fn translator_catalog_entry(object_id: u32) -> Option<TranslatorCatalogEntry> {
    residual_handle()
        .read()
        .ok()
        .and_then(|g| g.catalog.iter().find(|e| e.object_id == object_id).cloned())
}

/// Wave 1005: dual-world residual — stamped presentation catalog size.
pub fn translator_catalog_len() -> usize {
    residual_handle().read().ok().map(|g| g.catalog.len()).unwrap_or(0)
}

pub fn translator_catalog_has_kind(object_id: u32, kind_name: &str) -> bool {
    translator_catalog_entry(object_id)
        .map(|e| {
            e.kind_names
                .iter()
                .any(|k| k == kind_name || k.eq_ignore_ascii_case(kind_name))
        })
        .unwrap_or(false)
}

pub fn translator_entry_is_local(entry: &TranslatorCatalogEntry) -> bool {
    let local = translator_local_team_name();
    !local.is_empty() && entry.team_name == local
}

/// Wave 1041: C++ InGameUI/ControlBar disguise residual — non-allied viewers
/// see disguise_as_template / disguise_as_team instead of the real identity.
pub fn translator_entry_apparent_template(entry: &TranslatorCatalogEntry) -> &str {
    if entry.disguised && !translator_entry_is_local(entry) {
        if let Some(ref t) = entry.disguise_as_template {
            if !t.is_empty() {
                return t.as_str();
            }
        }
    }
    entry.template_name.as_str()
}

/// Wave 1041: apparent team name for non-allied disguise viewers.
pub fn translator_entry_apparent_team(entry: &TranslatorCatalogEntry) -> String {
    if entry.disguised && !translator_entry_is_local(entry) {
        if let Some(ref t) = entry.disguise_as_team {
            if !t.is_empty() {
                return t.clone();
            }
        }
    }
    entry.team_name.clone()
}

pub fn translator_entry_has_kind(entry: &TranslatorCatalogEntry, kind_name: &str) -> bool {
    entry
        .kind_names
        .iter()
        .any(|k| k == kind_name || k.eq_ignore_ascii_case(kind_name))
}

/// Wave 974: iterate stamped catalog residual.
pub fn with_translator_catalog<F, R>(f: F) -> R
where
    F: FnOnce(&[TranslatorCatalogEntry]) -> R,
{
    let residual = residual_handle();
    let guard = residual.read().ok();
    match guard {
        Some(g) => f(&g.catalog),
        None => f(&[]),
    }
}
