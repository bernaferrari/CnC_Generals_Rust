use super::*;

pub struct TranslatorFactory {}

impl TranslatorFactory {
    pub fn new() -> Self {
        Self {}
    }

    /// Create a command translator
    pub fn create_command_translator() -> Arc<RwLock<CommandTranslator>> {
        Arc::new(RwLock::new(CommandTranslator::new()))
    }

    /// Create a selection translator  
    pub fn create_selection_translator() -> Arc<RwLock<dyn GameMessageTranslator>> {
        Arc::new(RwLock::new(SelectionTranslatorXlat::new()))
    }

    /// Create a window translator
    pub fn create_window_translator() -> Arc<RwLock<dyn GameMessageTranslator>> {
        Arc::new(RwLock::new(WindowTranslator::new()))
    }

    /// Create a meta event translator
    pub fn create_meta_event_translator() -> Arc<RwLock<dyn GameMessageTranslator>> {
        Arc::new(RwLock::new(MetaEventTranslator::new()))
    }

    /// Create a look-at translator
    pub fn create_look_at_translator() -> Arc<RwLock<dyn GameMessageTranslator>> {
        Arc::new(RwLock::new(LookAtTranslator::new()))
    }

    /// Create a hot key translator
    pub fn create_hot_key_translator() -> Arc<RwLock<dyn GameMessageTranslator>> {
        Arc::new(RwLock::new(HotKeyTranslator::new()))
    }

    /// Create a placement translator
    pub fn create_place_event_translator() -> Arc<RwLock<dyn GameMessageTranslator>> {
        Arc::new(RwLock::new(PlaceEventTranslator::new()))
    }

    /// Create a GUI command translator
    pub fn create_gui_command_translator() -> Arc<RwLock<dyn GameMessageTranslator>> {
        Arc::new(RwLock::new(GUICommandTranslator::new()))
    }

    /// Create a hint spy translator
    pub fn create_hint_spy() -> Arc<RwLock<dyn GameMessageTranslator>> {
        Arc::new(RwLock::new(HintSpy::new()))
    }

}

impl Default for TranslatorFactory {
    fn default() -> Self {
        Self::new()
    }
}
