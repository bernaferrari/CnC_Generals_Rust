//! Layout and per-window script callback binding (FunctionLexicon parity).

use super::*;

mod layout_hooks;
mod window_hooks;

impl WindowManager {
    pub(crate) fn bind_layout_callbacks(
        &self,
        layout: &mut WindowLayout,
        layout_def: &WindowLayoutDefinition,
    ) {
        if !layout_def.init_callback.is_empty() {
            layout_hooks::bind_init(layout, layout_def.init_callback.as_str());
        }
        if !layout_def.update_callback.is_empty() {
            layout_hooks::bind_update(layout, layout_def.update_callback.as_str());
        }
        if !layout_def.shutdown_callback.is_empty() {
            layout_hooks::bind_shutdown(layout, layout_def.shutdown_callback.as_str());
        }
    }

    pub(crate) fn bind_window_callbacks(
        &self,
        window: &mut GameWindow,
        window_def: &WindowDefinition,
    ) {
        // C++ parseSystemCallback: TheFunctionLexicon->gameWinSystemFunc(nameToKey(str)).
        // "[None]" is not in the lexicon → NULL → createWindow skips winSetSystemFunc
        // and gadgets keep GadgetPushButtonSystem from gogoGadget*.
        if !is_none_callback_name(&window_def.system_callback) {
            window_hooks::bind_system(self, window, window_def.system_callback.as_str());
        }
        if !is_none_callback_name(&window_def.input_callback) {
            window_hooks::bind_input(window, window_def.input_callback.as_str());
        }
        if !is_none_callback_name(&window_def.tooltip_callback) {
            let name = window_def.tooltip_callback.as_str();
            if name != "GameWinDefaultTooltip" {
                warn!("Unimplemented tooltip callback '{}', using default.", name);
            }
            window.set_tooltip_callback(default_tooltip_callback);
        }
        if !is_none_callback_name(&window_def.draw_callback) {
            window_hooks::bind_draw(window, window_def.draw_callback.as_str());
        }

        if let Some(edit_data) = window.get_edit_data_mut() {
            edit_data.system_callback_string = window_def.system_callback.clone();
            edit_data.input_callback_string = window_def.input_callback.clone();
            edit_data.tooltip_callback_string = window_def.tooltip_callback.clone();
            edit_data.draw_callback_string = window_def.draw_callback.clone();
        }
    }
}
