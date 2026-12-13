//! ScriptActions-owned win/lose window tracking on its actual WindowManager.

use super::*;
use crate::gui::window_script::WindowLayoutDefinition;

/// A script outcome is either this immutable artwork definition or the
/// original callback tree. No GameWindow is allocated for a static banner.
pub(super) struct ScriptBanner {
    filename: String,
    source: BannerSource,
}

enum BannerSource {
    Native {
        artwork: &'static str,
        endpoints: (i32, i32, i32, i32),
    },
    Authored(WindowLayoutDefinition),
}

pub struct OutcomeBanner<'a> {
    pub frame: (i32, i32, i32, i32),
    pub image: (i32, i32, i32, i32),
    pub artwork: &'a str,
}

impl ScriptBanner {
    fn native(filename: &str) -> Option<Self> {
        // WindowZH.big, Window/Menus. All four use 800 × 600 and an image
        // inset three authored pixels on every edge, with distinct frame bounds.
        let name = filename.rsplit(['/', '\\']).next()?;
        let (artwork, endpoints) = match name.to_ascii_lowercase().as_str() {
            "victorious.wnd" => ("Victorious", (96, 120, 702, 345)),
            "defeat.wnd" => ("Defeated", (96, 120, 700, 340)),
            "localdefeat.wnd" => ("Defeated", (96, 117, 702, 342)),
            "observerquit.wnd" => ("GameOver", (99, 117, 705, 342)),
            _ => return None,
        };
        Some(Self {
            filename: filename.into(),
            source: BannerSource::Native { artwork, endpoints },
        })
    }

    fn supported(def: &WindowLayoutDefinition) -> bool {
        let [root] = def.windows.as_slice() else {
            return false;
        };
        let [image] = root.children.as_slice() else {
            return false;
        };
        // ScriptActions.cpp:doVictory/doDefeat/doLocalDefeat. Preserve
        // callback dispatch for a mod that replaces one of these screens.
        matches!(
            root.name.as_str(),
            "Victorious.wnd:"
                | "Defeat.wnd:Defeat"
                | "LocalDefeat.wnd:"
                | "ObserverQuit.wnd:Defeat"
        ) && image.children.is_empty()
            && image.status.contains(WindowStatus::IMAGE)
            && image
                .enabled_draw_data
                .first()
                .and_then(|entry| entry.image.as_ref())
                .is_some()
            && [
                &def.init_callback,
                &def.update_callback,
                &def.shutdown_callback,
            ]
            .iter()
            .all(|name| is_none_callback_name(name))
            && [root, image].into_iter().all(|win| {
                win.window_type == "USER"
                    && win.raw_screen_rect.is_some()
                    && !win
                        .status
                        .intersects(WindowStatus::HIDDEN | WindowStatus::SEE_THRU)
                    && win.text.is_empty()
                    && win.text_label.is_empty()
                    && [
                        &win.system_callback,
                        &win.draw_callback,
                        &win.input_callback,
                        &win.tooltip_callback,
                    ]
                    .iter()
                    .all(|name| is_none_callback_name(name))
            })
    }
}

impl WindowManager {
    pub fn host_draws_outcomes(&self) -> bool {
        self.host_draws_outcomes
    }

    pub fn set_host_draws_outcomes(
        &mut self,
        enabled: bool,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        self.host_draws_outcomes = enabled;
        // Switching to the original HUD mid-banner must not lose the result.
        if !enabled
            && !self.native_layouts_only
            && let Some(banner) = self.script_banner.take()
        {
            let definition = match banner.source {
                BannerSource::Authored(definition) => definition,
                BannerSource::Native { .. } => {
                    let Ok(definition) = self.read_layout_definition(&banner.filename) else {
                        return;
                    };
                    definition
                }
            };
            self.instantiate_script_message(&banner.filename, &definition, effects);
        }
    }

    pub fn outcome_banner(&self) -> Option<OutcomeBanner<'_>> {
        let definition = match &self.script_banner.as_ref()?.source {
            BannerSource::Authored(definition) => definition,
            BannerSource::Native {
                artwork,
                endpoints: (left, top, right, bottom),
            } => {
                // Match resolve_window_rect: scale absolute endpoints, then
                // subtract. Scaling widths or the inset separately loses pixels.
                let x = |value: i32| (value as f32 * (self.screen_size.0 as f32 / 800.0)) as i32;
                let y = |value: i32| (value as f32 * (self.screen_size.1 as f32 / 600.0)) as i32;
                let bounds = |inset: i32| {
                    let (l, t) = (x(left + inset), y(top + inset));
                    (l, t, x(right - inset) - l, y(bottom - inset) - t)
                };
                return Some(OutcomeBanner {
                    frame: bounds(0),
                    image: bounds(3),
                    artwork,
                });
            }
        };
        let root = definition.windows.first()?;
        let image = root.children.first()?;
        Some(OutcomeBanner {
            frame: self.resolve_window_rect(root, None),
            // Both SCREENRECTs have absolute authored endpoints.
            image: self.resolve_window_rect(image, None),
            artwork: &image.enabled_draw_data.first()?.image.as_ref()?.name,
        })
    }
    /// C++ `winCreateFromScript`: destroy the prior tracked window first, then
    /// retain the exact newly loaded window if the layout exists.
    pub fn create_script_message_window(
        &mut self,
        layout_filename: &str,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        self.create_script_message_window_with_effects(layout_filename, effects);
    }

    /// Authored per-window Create/ScriptCreate callbacks run immediately with
    /// the same receiving operation services, before layout init or later actions.
    pub fn create_script_message_window_with_effects(
        &mut self,
        layout_filename: &str,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        self.destroy_script_message_window_with_effects(effects);
        if self.native_layouts_only {
            self.script_banner = ScriptBanner::native(layout_filename).map(Box::new);
            return;
        }
        let Ok(definition) = self.read_layout_definition(layout_filename) else {
            return;
        };
        if self.host_draws_outcomes && ScriptBanner::supported(&definition) {
            self.script_banner = Some(Box::new(ScriptBanner {
                filename: layout_filename.into(),
                source: BannerSource::Authored(definition),
            }));
        } else {
            self.instantiate_script_message(layout_filename, &definition, effects);
        }
    }

    fn instantiate_script_message(
        &mut self,
        filename: &str,
        definition: &WindowLayoutDefinition,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        if let Ok((_, info)) = self.instantiate_layout_definition(filename, definition, effects) {
            self.script_message_window = info.windows.first().map(Rc::downgrade);
        }
    }
    pub fn destroy_script_message_window_with_effects(
        &mut self,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        self.script_banner = None;
        let Some(window) = self
            .script_message_window
            .take()
            .and_then(|window| window.upgrade())
        else {
            return;
        };
        let id = window.borrow().get_id();
        if !self
            .window_by_id
            .get(&id)
            .and_then(Weak::upgrade)
            .is_some_and(|registered| Rc::ptr_eq(&registered, &window))
        {
            return;
        }
        let _ = self.destroy_window(window);
        self.flush_destroy_queue_with_effects(effects);
    }

    /// C++ `winDestroy(m_messageWindow)`. The weak handle prevents the manager
    /// from owning a window twice and keeps the target tied to this registry.
    pub fn destroy_script_message_window(
        &mut self,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        self.destroy_script_message_window_with_effects(effects);
    }

    fn replace_script_message_window_with(
        &mut self,
        load_window: impl FnOnce(&mut Self) -> Option<Rc<RefCell<GameWindow>>>,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) -> Option<WindowId> {
        self.destroy_script_message_window(effects);
        let window = load_window(self)?;
        let window_id = window.borrow().get_id();
        self.script_message_window = Some(Rc::downgrade(&window));
        Some(window_id)
    }

    #[cfg(test)]
    pub(crate) fn script_message_window_id_for_test(&self) -> Option<WindowId> {
        let window = self.script_message_window.as_ref()?.upgrade()?;
        let window_id = window.borrow().get_id();
        self.window_by_id
            .get(&window_id)
            .and_then(Weak::upgrade)
            .filter(|registered| Rc::ptr_eq(registered, &window))
            .map(|_| window_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_outcomes_never_read_scripts_and_rescale_after_resize() {
        crate::test_support::ensure_ambient_host();
        let mut manager = WindowManager::new();
        manager.set_native_layouts_only(true);
        manager.bind_layout_source(|path| panic!("unexpected banner layout {path}"));
        manager.set_screen_size(800, 600);
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            for (file, art, frame, image) in [
                (
                    "Menus/Victorious.wnd",
                    "Victorious",
                    (96, 120, 606, 225),
                    (99, 123, 600, 219),
                ),
                (
                    "Menus/Defeat.wnd",
                    "Defeated",
                    (96, 120, 604, 220),
                    (99, 123, 598, 214),
                ),
                (
                    "Menus/LocalDefeat.wnd",
                    "Defeated",
                    (96, 117, 606, 225),
                    (99, 120, 600, 219),
                ),
                (
                    r"Menus\ObserverQuit.wnd",
                    "GameOver",
                    (99, 117, 606, 225),
                    (102, 120, 600, 219),
                ),
            ] {
                manager.create_script_message_window(file, effects);
                let banner = manager.outcome_banner().unwrap();
                assert_eq!(
                    (banner.artwork, banner.frame, banner.image),
                    (art, frame, image)
                );
                assert_eq!(manager.window_count(), 0);
            }
            manager.set_screen_size(1280, 720);
            let banner = manager.outcome_banner().unwrap();
            assert_eq!(banner.frame, (158, 140, 970, 270));
            assert_eq!(banner.image, (163, 144, 960, 262));
            manager.create_script_message_window("Menus/Unknown.wnd", effects);
            assert!(manager.outcome_banner().is_none());
        });
    }

    fn create_window(manager: &mut WindowManager) -> Option<Rc<RefCell<GameWindow>>> {
        manager.test_create_window(None, 0, 0, 10, 10).ok()
    }

    #[test]
    fn script_message_window_is_owned_by_its_exact_manager_even_for_same_id() {
        crate::test_support::ensure_ambient_host();
        let mut first = WindowManager::new();
        let mut second = WindowManager::new();

        let first_id =             crate::gui::game_window::WindowEventEffects::with_standalone(|effects| first.replace_script_message_window_with(create_window, effects))
            .expect("first manager creates its message window");
        let second_id =             crate::gui::game_window::WindowEventEffects::with_standalone(|effects| second.replace_script_message_window_with(create_window, effects))
            .expect("second manager creates its message window");
        assert_eq!(first_id, second_id, "fresh managers both allocate ID one");
        assert_eq!(first.script_message_window_id_for_test(), Some(first_id));
        assert_eq!(second.script_message_window_id_for_test(), Some(second_id));

        first.test_destroy_script_message_window();
        assert!(first.get_window_by_id(first_id).is_none());
        assert!(second.get_window_by_id(second_id).is_some());
        assert_eq!(first.script_message_window_id_for_test(), None);
        assert_eq!(second.script_message_window_id_for_test(), Some(second_id));

        second.test_destroy_script_message_window();
        assert!(second.get_window_by_id(second_id).is_none());
    }

    #[test]
    fn external_destroy_and_reused_id_do_not_redirect_a_stale_script_pointer() {
        crate::test_support::ensure_ambient_host();
        let mut manager = WindowManager::new();
        let tracked_id =             crate::gui::game_window::WindowEventEffects::with_standalone(|effects| manager.replace_script_message_window_with(create_window, effects))
            .expect("create tracked window");
        let old_window = manager
            .get_window_by_id(tracked_id)
            .expect("tracked window is registered");

        manager.destroy_window(old_window.clone()).unwrap();
        manager.test_flush_destroy_queue();
        let replacement = manager
            .test_create_window_with_id(None, 0, 0, 10, 10, tracked_id)
            .expect("reuse numeric ID after external destruction");
        manager.test_destroy_script_message_window();

        let still_registered = manager
            .get_window_by_id(tracked_id)
            .expect("replacement remains registered");
        assert!(Rc::ptr_eq(&still_registered, &replacement));
        assert_eq!(manager.script_message_window_id_for_test(), None);
    }

    #[test]
    fn manager_shutdown_leaves_a_stale_weak_owner_harmless() {
        crate::test_support::ensure_ambient_host();
        let mut manager = WindowManager::new();
        let tracked_id =             crate::gui::game_window::WindowEventEffects::with_standalone(|effects| manager.replace_script_message_window_with(create_window, effects))
            .expect("create tracked window");
        assert_eq!(
            manager.script_message_window_id_for_test(),
            Some(tracked_id)
        );

        manager.test_destroy_all_windows();
        assert!(manager.get_window_by_id(tracked_id).is_none());
        manager.test_destroy_script_message_window();
        assert_eq!(manager.script_message_window_id_for_test(), None);
    }

    #[test]
    fn failed_replacement_destroys_and_clears_the_previous_window_first() {
        crate::test_support::ensure_ambient_host();
        let mut manager = WindowManager::new();
        let previous_id =             crate::gui::game_window::WindowEventEffects::with_standalone(|effects| manager.replace_script_message_window_with(create_window, effects))
            .expect("create previous message window");
        assert_eq!(
            manager.script_message_window_id_for_test(),
            Some(previous_id)
        );

        assert_eq!(
            crate::gui::game_window::WindowEventEffects::with_standalone(|effects| manager.replace_script_message_window_with(|_| None, effects)),
            None,
            "a missing replacement layout leaves no tracked message window"
        );
        assert!(manager.get_window_by_id(previous_id).is_none());
        assert_eq!(manager.script_message_window_id_for_test(), None);
    }
}
