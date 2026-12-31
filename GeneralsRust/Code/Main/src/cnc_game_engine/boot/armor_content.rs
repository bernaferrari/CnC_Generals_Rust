use super::*;
use crate::assets::armor_content::select_armor_source;

impl CnCGameEngine {
    pub(super) fn load_application_armor_definitions(
        assets: &StartupAssets,
    ) -> Result<Arc<generals_sim::armor::ArmorDefinitions>, String> {
        select_armor_source(|path| {
            // The existing loose/archive resolver is unchanged. A singleton
            // request ensures its eager collection cannot touch the next path.
            let texts = Self::load_startup_ini_texts(&[path], Some(assets))?;
            Ok(texts.into_iter().next().map(|(_, text)| text))
        })
    }
}
