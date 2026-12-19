// Split from `gui/shell/base.rs` dump. Included by `base/mod.rs`.
#[cfg(test)]
mod tests {
    use crate::gui::game_window::WindowEventEffects;
    use super::*;
    use std::cell::RefCell as StdRefCell;
    use std::rc::Rc as StdRc;
    use std::sync::{Mutex, OnceLock};

    #[test]
    fn score_push_payload_is_owned_while_deferred_and_plain_push_supersedes_it() {
        if crate::gui::window_manager::resolve_window_script_path("Menus/MainMenu.wnd").is_err() {
            eprintln!("SKIP score_push_payload_is_owned_while_deferred_and_plain_push_supersedes_it: retail assets missing");
            return;
        }
        crate::test_support::ensure_ambient_host();
        let test_owner = crate::gui::window_manager::WindowManagerOwner::new();
        { // was test_owner.with_scope
            let mut shell = Shell::new();
            shell.initialized = true;
            let events = StdRc::new(StdRefCell::new(Vec::new()));
            let mut top = TestLayout::new("existing.wnd", false, events);
            top.hidden = false;
            shell.screen_stack.push(Box::new(top));
            let snapshot =
                |frame| crate::gui::callbacks::score_screen::ScoreScreenAcademySnapshot {
                    end_frame: frame,
                    show_advice: true,
                    advice: game_engine::common::rts::AcademyAdviceInfo::default(),
                    player_roster: None,
                    is_single_player: None,
                    is_skirmish: None,
                    session_difficulty: None,
                    skirmish_outcome: None,
                    replay_multiplayer: None,
                    map_name: String::new(),
                    recorded_replay: None,
                };
            shell.test_push_score_screen(snapshot(100), false).unwrap();
            assert_eq!(
                shell.pending_score_snapshot.as_ref().unwrap().end_frame,
                100
            );
            WindowEventEffects::with_standalone(|effects| shell.screen_stack.last_mut().unwrap().hide_with_effects(false, effects));
            shell.test_push_score_screen(snapshot(700), false).unwrap();
            assert_eq!(
                shell.pending_score_snapshot.as_ref().unwrap().end_frame,
                700
            );
            WindowEventEffects::with_standalone(|effects| shell.screen_stack.last_mut().unwrap().hide_with_effects(false, effects));
            shell.test_push("Menus/MainMenu.wnd", false).unwrap();
            assert!(shell.pending_score_snapshot.is_none());
        }
    }

    fn shell_global_test_lock() -> &'static Mutex<()> {
        static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| Mutex::new(()))
    }

    #[derive(Clone)]
    struct TestLayout {
        filename: String,
        hidden: bool,
        state: LayoutState,
        events: StdRc<StdRefCell<Vec<String>>>,
    }

    struct ReentrantQueueLayout {
        events: StdRc<StdRefCell<Vec<String>>>,
        hidden: bool,
        state: LayoutState,
    }

    impl ReentrantQueueLayout {
        fn new(events: StdRc<StdRefCell<Vec<String>>>) -> Self {
            Self {
                events,
                hidden: false,
                state: LayoutState::Active,
            }
        }
    }

    impl WindowLayout for ReentrantQueueLayout {
        fn get_filename(&self) -> &str {
            "reentrant-queue.wnd"
        }

        fn run_init_with_effects(&mut self, _data: Option<&dyn std::any::Any>, _effects: &mut crate::gui::game_window::WindowEventEffects<'_>) -> Result<(), ShellError> {
            self.state = LayoutState::Active;
            Ok(())
        }

        fn run_update_with_effects(&mut self, _data: Option<&dyn std::any::Any>, _effects: &mut crate::gui::game_window::WindowEventEffects<'_>) -> Result<(), ShellError> {
            Ok(())
        }

        fn run_shutdown_with_effects(&mut self, immediate_pop: &mut bool, _effects: &mut crate::gui::game_window::WindowEventEffects<'_>) -> Result<(), ShellError> {
            self.events.borrow_mut().push("shutdown".to_string());
            let events = self.events.clone();
            queue_shell_operation(_effects, move |_| events.borrow_mut().push("queued".to_string()));
            *immediate_pop = true;
            self.hidden = true;
            self.state = LayoutState::ShuttingDown;
            Ok(())
        }

        fn hide_with_effects(&mut self, hide: bool, _effects: &mut crate::gui::game_window::WindowEventEffects<'_>) {
            self.hidden = hide;
        }

        fn is_hidden(&self) -> bool {
            self.hidden
        }

        fn bring_forward_with_effects(&mut self, _effects: &mut crate::gui::game_window::WindowEventEffects<'_>) {}

        fn destroy_windows_with_effects(&mut self, _effects: &mut crate::gui::game_window::WindowEventEffects<'_>) {
            self.events.borrow_mut().push("destroy".to_string());
            self.state = LayoutState::Destroying;
        }

        fn get_state(&self) -> LayoutState {
            self.state
        }

        fn set_state(&mut self, state: LayoutState) {
            self.state = state;
        }
    }

    impl TestLayout {
        fn new(filename: &str, hidden: bool, events: StdRc<StdRefCell<Vec<String>>>) -> Self {
            Self {
                filename: filename.to_string(),
                hidden,
                state: LayoutState::Initializing,
                events,
            }
        }
    }

    impl WindowLayout for TestLayout {
        fn get_filename(&self) -> &str {
            &self.filename
        }

        fn run_init_with_effects(&mut self, _data: Option<&dyn std::any::Any>, _effects: &mut crate::gui::game_window::WindowEventEffects<'_>) -> Result<(), ShellError> {
            self.hidden = false;
            self.state = LayoutState::Active;
            self.events
                .borrow_mut()
                .push(format!("init:{}", self.filename));
            Ok(())
        }

        fn run_update_with_effects(&mut self, _data: Option<&dyn std::any::Any>, _effects: &mut crate::gui::game_window::WindowEventEffects<'_>) -> Result<(), ShellError> {
            Ok(())
        }

        fn run_shutdown_with_effects(&mut self, _immediate_pop: &mut bool, _effects: &mut crate::gui::game_window::WindowEventEffects<'_>) -> Result<(), ShellError> {
            self.hidden = true;
            self.state = LayoutState::ShuttingDown;
            self.events
                .borrow_mut()
                .push(format!("shutdown:{}", self.filename));
            Ok(())
        }

        fn hide_with_effects(&mut self, hide: bool, _effects: &mut crate::gui::game_window::WindowEventEffects<'_>) {
            self.hidden = hide;
            self.events
                .borrow_mut()
                .push(format!("hide:{}:{}", self.filename, hide));
        }

        fn is_hidden(&self) -> bool {
            self.hidden
        }

        fn bring_forward_with_effects(&mut self, _effects: &mut crate::gui::game_window::WindowEventEffects<'_>) {
            self.events
                .borrow_mut()
                .push(format!("bring_forward:{}", self.filename));
        }

        fn set_first_window_image(&mut self) {
            self.events
                .borrow_mut()
                .push(format!("set_first_window_image:{}", self.filename));
        }

        fn destroy_windows_with_effects(&mut self, _effects: &mut crate::gui::game_window::WindowEventEffects<'_>) {
            self.state = LayoutState::Destroying;
            self.events
                .borrow_mut()
                .push(format!("destroy:{}", self.filename));
        }

        fn get_state(&self) -> LayoutState {
            self.state
        }

        fn set_state(&mut self, state: LayoutState) {
            self.state = state;
        }
    }

    #[test]
    fn test_shell_creation() {
        crate::test_support::ensure_ambient_host();
        let test_owner = crate::gui::window_manager::WindowManagerOwner::new();
        { // was test_owner.with_scope
            let shell = Shell::new();
            assert_eq!(shell.get_screen_count(), 0);
            assert!(shell.is_shell_active());
            assert!(!shell.shell_map_on);
        }
    }

    #[test]
    fn test_shell_init() {
        crate::test_support::ensure_ambient_host();
        let test_owner = crate::gui::window_manager::WindowManagerOwner::new();
        { // was test_owner.with_scope
            let mut shell = Shell::new();
            assert!(shell.init().is_ok());
            assert!(shell.initialized);
        }
    }

    #[test]
    fn test_push_before_init() {
        crate::test_support::ensure_ambient_host();
        let test_owner = crate::gui::window_manager::WindowManagerOwner::new();
        { // was test_owner.with_scope
            let mut shell = Shell::new();
            let result = shell.test_push("test.wnd", false);
            assert!(matches!(result, Err(ShellError::NotInitialized)));
        }
    }

    #[test]
    fn test_push_empty_filename() {
        crate::test_support::ensure_ambient_host();
        let test_owner = crate::gui::window_manager::WindowManagerOwner::new();
        { // was test_owner.with_scope
            let mut shell = Shell::new();
            shell.init().unwrap();
            let result = shell.test_push("", false);
            assert!(matches!(result, Err(ShellError::LayoutNotFound(_))));
        }
    }

    #[test]
    fn test_pop_empty_stack() {
        crate::test_support::ensure_ambient_host();
        let test_owner = crate::gui::window_manager::WindowManagerOwner::new();
        { // was test_owner.with_scope
            let mut shell = Shell::new();
            shell.init().unwrap();
            let result = shell.test_pop();
            assert!(matches!(result, Err(ShellError::EmptyStack)));
        }
    }

    #[test]
    fn test_basic_window_layout() {
        crate::test_support::ensure_ambient_host();
        let mut layout = BasicWindowLayout::new("test.wnd".to_string());

        assert_eq!(layout.get_filename(), "test.wnd");
        assert!(layout.is_hidden());
        assert_eq!(layout.get_state(), LayoutState::Initializing);

        // Missing .wnd files should fail to initialize instead of silently succeeding.
        assert!(matches!(
            WindowEventEffects::with_standalone(|effects| layout.run_init_with_effects(None, effects)),
            Err(ShellError::LayoutError(_))
        ));
        assert!(layout.is_hidden());
        assert_eq!(layout.get_state(), LayoutState::Initializing);

        let mut immediate = false;
        WindowEventEffects::with_standalone(|effects| layout.run_shutdown_with_effects(&mut immediate, effects)).unwrap();
        assert!(layout.is_hidden());
        assert_eq!(layout.get_state(), LayoutState::ShuttingDown);
    }

    #[test]
    fn test_coord2d() {
        crate::test_support::ensure_ambient_host();
        let coord = Coord2D::new(10, 20);
        assert_eq!(coord.x, 10);
        assert_eq!(coord.y, 20);

        let zero = Coord2D::zero();
        assert_eq!(zero.x, 0);
        assert_eq!(zero.y, 0);
    }

    #[test]
    fn test_color() {
        crate::test_support::ensure_ambient_host();
        let color = Color::new(255, 128, 64, 200);
        assert_eq!(color.r, 255);
        assert_eq!(color.g, 128);
        assert_eq!(color.b, 64);
        assert_eq!(color.a, 200);

        let black = Color::black();
        assert_eq!(black.r, 0);
        assert_eq!(black.a, 255);
    }

    #[test]
    fn test_shell_menu_scheme() {
        crate::test_support::ensure_ambient_host();
        let mut scheme = ShellMenuScheme::new("test".to_string());
        assert_eq!(scheme.name, "test");
        assert_eq!(scheme.images.len(), 0);
        assert_eq!(scheme.lines.len(), 0);

        let image = ShellMenuSchemeImage::new(
            "test_image".to_string(),
            Coord2D::new(10, 10),
            Coord2D::new(100, 100),
        );
        scheme.add_image(image);
        assert_eq!(scheme.images.len(), 1);

        let line = ShellMenuSchemeLine::new(
            Coord2D::new(0, 0),
            Coord2D::new(100, 100),
            2,
            Color::white(),
        );
        scheme.add_line(line);
        assert_eq!(scheme.lines.len(), 1);
    }

    #[test]
    fn test_scheme_manager() {
        crate::test_support::ensure_ambient_host();
        let mut manager = ShellMenuSchemeManager::new();
        manager.init().unwrap();

        let scheme = manager.new_shell_menu_scheme("test_scheme".to_string());
        assert_eq!(scheme.name, "test_scheme");

        manager.set_shell_menu_scheme("test_scheme");
        // Should not crash when drawing
        { let mut __dc = crate::gui::window_draw_context::WindowDrawContext::new(None, Default::default()); manager.draw(&mut __dc); }
    }

    #[test]
    fn test_scheme_manager_clears_current_scheme_on_empty_name() {
        crate::test_support::ensure_ambient_host();
        let mut manager = ShellMenuSchemeManager::new();
        manager.new_shell_menu_scheme("test_scheme".to_string());
        manager.set_shell_menu_scheme("test_scheme");
        assert_eq!(manager.current_scheme.as_deref(), Some("test_scheme"));
        manager.set_shell_menu_scheme("");
        assert!(manager.current_scheme.is_none());
    }

    #[test]
    fn test_scheme_manager_replaces_duplicates_in_cpp_list_order() {
        crate::test_support::ensure_ambient_host();
        let mut manager = ShellMenuSchemeManager::new();

        manager.new_shell_menu_scheme("first".to_string());
        manager.new_shell_menu_scheme("second".to_string());
        manager
            .new_shell_menu_scheme("FIRST".to_string())
            .add_line(ShellMenuSchemeLine::new(
                Coord2D::new(1, 2),
                Coord2D::new(3, 4),
                5,
                Color::white(),
            ));

        assert_eq!(manager.scheme_order, vec!["second", "first"]);
        assert_eq!(manager.schemes["first"].lines.len(), 1);
        assert!(manager.schemes["first"].images.is_empty());
    }

    #[test]
    fn test_parse_shell_menu_schemes_replaces_duplicate_blocks() {
        crate::test_support::ensure_ambient_host();
        let mut manager = ShellMenuSchemeManager::new();

        manager.parse_shell_menu_schemes(
            r#"
ShellMenuScheme Alpha
  ImagePart
    Position = 1 2
    Size = 3 4
    ImageName = stale
  EndImagePart
End
ShellMenuScheme Beta
End
ShellMenuScheme Alpha
  LinePart
    StartPosition = 5 6
    EndPosition = 7 8
    Color = 4294967295
    Width = 9
  EndLinePart
End
"#,
        );

        assert_eq!(manager.scheme_order, vec!["beta", "alpha"]);
        let alpha = &manager.schemes["alpha"];
        assert!(alpha.images.is_empty());
        assert_eq!(alpha.lines.len(), 1);
        assert_eq!(alpha.lines[0].width, 9);
    }

    #[test]
    fn test_shell_menu_scheme_discovery_uses_deterministic_order() {
        crate::test_support::ensure_ambient_host();
        use std::fs;
        use std::time::{SystemTime, UNIX_EPOCH};

        let _guard = shell_global_test_lock()
            .lock()
            .unwrap_or_else(|e| e.into_inner());

        struct CwdGuard(PathBuf);
        impl Drop for CwdGuard {
            fn drop(&mut self) {
                let _ = std::env::set_current_dir(&self.0);
            }
        }

        struct ModDirGuard(Option<String>);
        impl Drop for ModDirGuard {
            fn drop(&mut self) {
                if let Some(global) = get_global_data() {
                    global.write().mod_dir = self.0.take().unwrap_or_default();
                }
            }
        }

        let original_dir = std::env::current_dir().unwrap();
        let _cwd_guard = CwdGuard(original_dir);

        let temp_root = std::env::temp_dir().join(format!(
            "shell_menu_scheme_order_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(temp_root.join("Data/INI/Default")).unwrap();
        fs::create_dir_all(temp_root.join("Data/INI")).unwrap();
        fs::create_dir_all(
            temp_root.join("windows_game/extracted_big_files/INIZH/Data/INI/Default"),
        )
        .unwrap();
        fs::create_dir_all(temp_root.join("windows_game/extracted_big_files/INIZH/Data/INI"))
            .unwrap();
        fs::create_dir_all(
            temp_root.join("windows_game/extracted_big_files_v2/INIZH/Data/INI/Default"),
        )
        .unwrap();
        fs::create_dir_all(temp_root.join("windows_game/extracted_big_files_v2/INIZH/Data/INI"))
            .unwrap();

        for path in [
            temp_root.join("Data/INI/Default/ShellMenuScheme.ini"),
            temp_root.join("Data/INI/ShellMenuScheme.ini"),
            temp_root.join(
                "windows_game/extracted_big_files/INIZH/Data/INI/Default/ShellMenuScheme.ini",
            ),
            temp_root.join("windows_game/extracted_big_files/INIZH/Data/INI/ShellMenuScheme.ini"),
            temp_root.join(
                "windows_game/extracted_big_files_v2/INIZH/Data/INI/Default/ShellMenuScheme.ini",
            ),
            temp_root
                .join("windows_game/extracted_big_files_v2/INIZH/Data/INI/ShellMenuScheme.ini"),
        ] {
            fs::write(path, b"").unwrap();
        }

        std::env::set_current_dir(&temp_root).unwrap();

        let old_mod_dir = if let Some(global) = get_global_data() {
            let mut global = global.write();
            let old = global.mod_dir.clone();
            global.mod_dir.clear();
            Some(old)
        } else {
            None
        };
        let _mod_dir_guard = ModDirGuard(old_mod_dir);

        let files = discover_shell_menu_scheme_ini_files();
        let expected = vec![
            fs::canonicalize(temp_root.join("Data/INI/Default/ShellMenuScheme.ini")).unwrap(),
            fs::canonicalize(temp_root.join("Data/INI/ShellMenuScheme.ini")).unwrap(),
            fs::canonicalize(temp_root.join(
                "windows_game/extracted_big_files/INIZH/Data/INI/Default/ShellMenuScheme.ini",
            ))
            .unwrap(),
            fs::canonicalize(
                temp_root
                    .join("windows_game/extracted_big_files/INIZH/Data/INI/ShellMenuScheme.ini"),
            )
            .unwrap(),
            fs::canonicalize(temp_root.join(
                "windows_game/extracted_big_files_v2/INIZH/Data/INI/Default/ShellMenuScheme.ini",
            ))
            .unwrap(),
            fs::canonicalize(
                temp_root
                    .join("windows_game/extracted_big_files_v2/INIZH/Data/INI/ShellMenuScheme.ini"),
            )
            .unwrap(),
        ];

        assert!(
            files.ends_with(&expected),
            "expected temp roots at end of discovery order; files={files:?}"
        );
    }

    #[test]
    fn test_animation_manager() {
        crate::test_support::ensure_ambient_host();
        let mut manager = AnimateWindowManager::new();
        assert!(manager.is_finished());

        let window = Rc::new(RefCell::new(GameWindow::new()));
        manager.register_window(window, AnimationType::SlideRight, true, 100, 0);
        assert!(!manager.is_finished());

        // Animation should not be finished immediately
        manager.update();
        // Note: In a real test, we'd need to wait for the duration to pass
    }

    #[test]
    fn animation_slide_start_positions_match_cpp_display_width_travel() {
        crate::test_support::ensure_ambient_host();
        let mut manager = AnimateWindowManager::new();
        manager.set_screen_size(800, 600);

        let right_window = Rc::new(RefCell::new(GameWindow::new()));
        right_window.borrow_mut().set_position(25, 40).unwrap();
        right_window.borrow_mut().test_set_size(120, 80).unwrap();
        manager.register_window(
            right_window.clone(),
            AnimationType::SlideRight,
            false,
            100,
            0,
        );
        assert_eq!(right_window.borrow().get_position(), (825, 40));

        let top_window = Rc::new(RefCell::new(GameWindow::new()));
        top_window.borrow_mut().set_position(25, 40).unwrap();
        top_window.borrow_mut().test_set_size(120, 80).unwrap();
        manager.register_window(top_window.clone(), AnimationType::SlideTop, false, 100, 0);
        assert_eq!(top_window.borrow().get_position(), (25, -760));
    }

    #[test]
    fn shell_animation_adapter_updates_actual_window_and_restores_without_shared_model_state() {
        crate::test_support::ensure_ambient_host();
        let mut first = AnimateWindowManager::new();
        let mut second = AnimateWindowManager::new();
        let first_window = Rc::new(RefCell::new(GameWindow::new()));
        let second_window = Rc::new(RefCell::new(GameWindow::new()));
        first_window.borrow_mut().set_position(25, 40).unwrap();
        second_window.borrow_mut().set_position(90, 100).unwrap();
        first.register_window(
            first_window.clone(),
            AnimationType::SlideRight,
            true,
            100,
            0,
        );
        second.register_window(
            second_window.clone(),
            AnimationType::SlideBottomTimed,
            true,
            100,
            0,
        );
        let now = Instant::now() + Duration::from_secs(1);
        first.update_at(now);
        second.update_at(now);
        assert_eq!(first_window.borrow().get_position(), (785, 40));
        assert_eq!(second_window.borrow().get_position(), (90, 100));
        second.reverse_animate_window();
        second.update_at(Instant::now() + Duration::from_secs(1));
        assert_eq!(second_window.borrow().get_position(), (90, 900));
        first.reset();
        assert_eq!(first_window.borrow().get_position(), (25, 40));
        assert_eq!(second_window.borrow().get_position(), (90, 900));
    }

    #[test]
    fn shell_register_with_animate_manager_respects_global_animate_windows_flag() {
        crate::test_support::ensure_ambient_host();
        let test_owner = crate::gui::window_manager::WindowManagerOwner::new();
        { // was test_owner.with_scope
            let _guard = shell_global_test_lock()
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let global = game_engine::ini::ini_game_data::ensure_global_data();
            let old_animate_windows = {
                let mut data = global.write();
                let old = data.animate_windows;
                data.animate_windows = false;
                old
            };

            let mut shell = Shell::new();
            let window = Rc::new(RefCell::new(GameWindow::new()));
            window.borrow_mut().set_position(25, 40).unwrap();
            window.borrow_mut().test_set_size(120, 80).unwrap();

            shell.register_with_animate_manager(window.clone(), AnimationType::SlideRight, true, 0);

            assert_eq!(window.borrow().get_position(), (25, 40));
            assert!(shell.animate_window_manager.is_empty());

            global.write().animate_windows = old_animate_windows;
        }
    }

    #[test]
    fn test_animation_types() {
        crate::test_support::ensure_ambient_host();
        let anim = AnimationType::SlideRight;
        assert_eq!(anim, AnimationType::SlideRight);
        assert_ne!(anim, AnimationType::Spiral);
    }

    #[test]
    fn test_window_rect() {
        crate::test_support::ensure_ambient_host();
        let rect = WindowRect::new(10, 20, 100, 200);
        assert_eq!(rect.x, 10);
        assert_eq!(rect.y, 20);
        assert_eq!(rect.width, 100);
        assert_eq!(rect.height, 200);

        let zero = WindowRect::zero();
        assert_eq!(zero.x, 0);
        assert_eq!(zero.width, 0);
    }

    #[test]
    fn test_global_shell() {
        crate::test_support::ensure_ambient_host();
        let mut shell = Shell::new();
        assert!(shell.init().is_ok());
        assert!(shell.is_shell_active());
    }

    #[test]
    fn reentrant_shell_operations_drain_at_lifecycle_boundary_and_survive_unwind() {
        crate::test_support::ensure_ambient_host();
        let test_owner = crate::gui::window_manager::WindowManagerOwner::new();
        let _guard = shell_global_test_lock()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let events = StdRc::new(StdRefCell::new(Vec::new()));

        let _ = test_owner.with_shell_mut(|shell| {
            shell.screen_stack.clear();
            shell.initialized = true;
            shell
                .screen_stack
                .push(Box::new(ReentrantQueueLayout::new(events.clone())));
        });
        let mut messages = Vec::new();
        let mut ime = crate::gui::ime_manager::ImeManager::new();
        let mut effects = crate::gui::game_window::WindowEventEffects::new(&mut messages);
        effects.window_manager_owner = Some(&test_owner);
        effects.ime = Some(&mut ime);
        let pop = test_owner.with_shell_effects_mut(&mut effects, |shell, effects| {
            shell.pop_immediate(effects)
        });
        assert!(matches!(pop, Some(Ok(()))));
        assert_eq!(
            events.borrow().as_slice(),
            &["shutdown", "destroy", "queued"],
            "a layout callback queues work, which runs after pop lifecycle work but before the outer shell borrow releases"
        );

        let unwind_events = StdRc::new(StdRefCell::new(Vec::new()));
        let panic_events = unwind_events.clone();
        let trailing_events = unwind_events.clone();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            test_owner.queue_shell_operation_with_effects(move |_shell, _effects| {
                panic_events.borrow_mut().push("panicking".to_string());
                panic!("intentional queued shell operation panic");
            });
            test_owner.queue_shell_operation_with_effects(move |_shell, _effects| {
                trailing_events.borrow_mut().push("trailing".to_string());
            });
            let mut messages = Vec::new();
            let mut effects = crate::gui::game_window::WindowEventEffects::new(&mut messages);
            effects.window_manager_owner = Some(&test_owner);
            let _ = test_owner.with_shell_effects_mut(&mut effects, |_, _| ());
        }));
        assert!(result.is_err());
        assert_eq!(unwind_events.borrow().as_slice(), &["panicking"]);

        let mut messages = Vec::new();
        let mut effects = crate::gui::game_window::WindowEventEffects::new(&mut messages);
        effects.window_manager_owner = Some(&test_owner);
        let _ = test_owner.with_shell_effects_mut(&mut effects, |_, _| ());
        assert_eq!(
            unwind_events.borrow().as_slice(),
            &["panicking", "trailing"],
            "unstarted queued work must survive the previous callback unwind"
        );
    }

    fn test_shell_special_layouts() {
        let test_owner = crate::gui::window_manager::WindowManagerOwner::new();
        { // was test_owner.with_scope
            let mut shell = Shell::new();
            shell.init().unwrap();

            // Test save/load menu layout
            let _layout = shell.get_save_load_menu_layout().unwrap();

            // Test popup replay layout
            let _layout = shell.get_popup_replay_layout().unwrap();

            // Test options layout
            let layout = shell.get_options_layout(true);
            assert!(layout.is_some());

            WindowEventEffects::with_standalone(|effects| shell.destroy_options_layout(effects));
            let layout = shell.get_options_layout(false);
            assert!(layout.is_none());
        }
    }

    #[test]
    fn test_find_screen_by_filename_is_case_insensitive() {
        crate::test_support::ensure_ambient_host();
        let test_owner = crate::gui::window_manager::WindowManagerOwner::new();
        { // was test_owner.with_scope
            let mut shell = Shell::new();
            shell.init().unwrap();
            shell.screen_stack.push(Box::new(BasicWindowLayout::new(
                "Menus/MainMenu.wnd".to_string(),
            )));

            assert!(shell
                .find_screen_by_filename("menus/mainmenu.wnd")
                .is_some());
        }
    }

    #[test]
    fn test_shell_show_hide() {
        crate::test_support::ensure_ambient_host();
        let test_owner = crate::gui::window_manager::WindowManagerOwner::new();
        { // was test_owner.with_scope
            let _guard = shell_global_test_lock()
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            game_engine::common::ini::ini_game_data::init_global_data();
            if let Some(global) = get_global_data() {
                let mut global = global.write();
                global.initial_file.clear();
                global.shell_map_on = true;
            }
            if let Ok(mut logic) = gamelogic::system::game_logic::get_game_logic().lock() {
                logic.set_game_mode(GAME_NONE);
            }

            let mut shell = Shell::new();
            shell.init().unwrap();

            // Test hide/show functionality
            shell.test_hide(true);
            shell.test_hide(false);

            // Test shell map functionality
            WindowEventEffects::with_standalone(|effects| shell.show_shell_map(true, effects));
            assert!(shell.shell_map_on);

            WindowEventEffects::with_standalone(|effects| shell.show_shell_map(false, effects));
            assert!(!shell.shell_map_on);
        }
    }

    #[test]
    fn test_show_shell_does_not_push_main_menu_when_shell_map_is_on() {
        crate::test_support::ensure_ambient_host();
        let test_owner = crate::gui::window_manager::WindowManagerOwner::new();
        { // was test_owner.with_scope
            let _guard = shell_global_test_lock()
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            game_engine::common::ini::ini_game_data::init_global_data();
            if let Some(global) = get_global_data() {
                let mut global = global.write();
                global.initial_file.clear();
                global.shell_map_on = true;
            }
            if let Ok(mut logic) = gamelogic::system::game_logic::get_game_logic().lock() {
                logic.set_game_mode(GAME_NONE);
            }

            let mut shell = Shell::new();
            shell.init().unwrap();
            WindowEventEffects::with_standalone(|effects| shell.show_shell_map(true, effects));
            WindowEventEffects::with_standalone(|effects| shell.show_shell(false, effects)).unwrap();
            assert_eq!(shell.get_screen_count(), 0);
        }
    }

    #[test]
    fn shell_game_start_pushes_main_menu_when_stack_is_empty_like_cpp() {
        if crate::gui::window_manager::resolve_window_script_path("Menus/MainMenu.wnd").is_err() {
            eprintln!("SKIP shell_game_start_pushes_main_menu_when_stack_is_empty_like_cpp: retail assets missing");
            return;
        }
        crate::test_support::ensure_ambient_host();
        let test_owner = crate::gui::window_manager::WindowManagerOwner::new();
        { // was test_owner.with_scope
            let mut shell = Shell::new();
            shell.init().unwrap();

            WindowEventEffects::with_standalone(|effects| shell.show_main_menu_after_shell_game_start(effects)).unwrap();

            assert_eq!(shell.get_screen_count(), 1);
            assert_eq!(
                shell.top().map(|layout| layout.get_filename().to_string()),
                Some("Menus/MainMenu.wnd".to_string())
            );
        }
    }

    #[test]
    fn shell_game_start_reveals_existing_top_screen_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let test_owner = crate::gui::window_manager::WindowManagerOwner::new();
        { // was test_owner.with_scope
            let mut shell = Shell::new();
            shell.init().unwrap();
            let events = StdRc::new(StdRefCell::new(Vec::new()));
            shell.screen_stack.push(Box::new(TestLayout::new(
                "existing.wnd",
                true,
                events.clone(),
            )));

            WindowEventEffects::with_standalone(|effects| shell.show_main_menu_after_shell_game_start(effects)).unwrap();

            assert_eq!(shell.get_screen_count(), 1);
            assert_eq!(
                events.borrow().as_slice(),
                &[
                    "hide:existing.wnd:false".to_string(),
                    "bring_forward:existing.wnd".to_string(),
                ]
            );
        }
    }

    #[test]
    fn test_show_shell_map_reapplies_background_image_status() {
        crate::test_support::ensure_ambient_host();
        let test_owner = crate::gui::window_manager::WindowManagerOwner::new();
        { // was test_owner.with_scope
            let _guard = shell_global_test_lock()
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            game_engine::common::ini::ini_game_data::init_global_data();
            if let Some(global) = get_global_data() {
                let mut global = global.write();
                global.initial_file.clear();
                global.shell_map_on = false;
            }

            let events = StdRc::new(StdRefCell::new(Vec::new()));
            let mut shell = Shell::new();
            shell.init().unwrap();
            shell.set_shell_active(true);
            shell.background = Some(Box::new(TestLayout::new(
                "background.wnd",
                false,
                events.clone(),
            )));

            WindowEventEffects::with_standalone(|effects| shell.show_shell_map(false, effects));

            let event_log = events.borrow();
            let image_index = event_log
                .iter()
                .position(|event| event == "set_first_window_image:background.wnd")
                .expect("expected background image status to be reapplied");
            let hide_index = event_log
                .iter()
                .position(|event| event == "hide:background.wnd:false")
                .expect("expected background to be shown");
            assert!(image_index < hide_index);
        }
    }

    #[test]
    fn shell_update_uses_each_receiving_clients_shell_map_setting() {
        crate::test_support::ensure_ambient_host();
        let test_owner = crate::gui::window_manager::WindowManagerOwner::new();
        { // was test_owner.with_scope
            let _guard = shell_global_test_lock()
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            game_engine::common::ini::ini_game_data::init_global_data();
            if let Some(global) = get_global_data() {
                // Both clients deliberately disagree with this ambient value.
                global.write().shell_map_on = false;
            }

            let mut enabled_mailbox =
                crate::gui::campaign_launch_host_bridge::MenuHostMailbox::default();
            enabled_mailbox.configure_shell_map(
                crate::gui::campaign_launch_host_bridge::ShellMapSettings {
                    initial_file: String::new(),
                    enabled: true,
                    map: "ShellA".into(),
                },
            );
            let mut disabled_mailbox =
                crate::gui::campaign_launch_host_bridge::MenuHostMailbox::default();
            disabled_mailbox.configure_shell_map(
                crate::gui::campaign_launch_host_bridge::ShellMapSettings {
                    initial_file: String::new(),
                    enabled: false,
                    map: "ShellB".into(),
                },
            );

            let mut enabled_shell = Shell::new();
            enabled_shell.shell_map_on = true;
            enabled_shell.update_interval = Duration::ZERO;
            enabled_shell.background = Some(Box::new(BasicWindowLayout::new(
                "enabled-background.wnd".into(),
            )));
            let mut disabled_shell = Shell::new();
            disabled_shell.shell_map_on = true;
            disabled_shell.update_interval = Duration::ZERO;
            disabled_shell.background = Some(Box::new(BasicWindowLayout::new(
                "disabled-background.wnd".into(),
            )));

            let mut enabled_messages = Vec::new();
            let mut enabled_effects =
                crate::gui::game_window::WindowEventEffects::new(&mut enabled_messages);
            enabled_effects.window_manager_owner = Some(&test_owner);
            enabled_effects.menu_host = Some(&mut enabled_mailbox);
            enabled_shell.update_receiving(&mut enabled_effects).unwrap();

            let mut disabled_messages = Vec::new();
            let mut disabled_effects =
                crate::gui::game_window::WindowEventEffects::new(&mut disabled_messages);
            disabled_effects.window_manager_owner = Some(&test_owner);
            disabled_effects.menu_host = Some(&mut disabled_mailbox);
            disabled_shell.update_receiving(&mut disabled_effects).unwrap();

            assert!(enabled_shell.background.is_none());
            assert!(
                disabled_shell.background.is_some(),
                "the disabled receiving client must retain its background even while the peer has shell-map enabled"
            );
        }
    }

    #[test]
    fn test_shutdown_complete_keeps_clear_background_when_no_background_exists() {
        crate::test_support::ensure_ambient_host();
        let test_owner = crate::gui::window_manager::WindowManagerOwner::new();
        { // was test_owner.with_scope
            let mut shell = Shell::new();
            shell.clear_background = true;

            WindowEventEffects::with_standalone(|effects| shell.shutdown_complete(None, false, effects)).unwrap();

            assert!(shell.clear_background);
        }
    }

    #[test]
    fn test_reset_keeps_special_layouts_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let test_owner = crate::gui::window_manager::WindowManagerOwner::new();
        { // was test_owner.with_scope
            let events = StdRc::new(StdRefCell::new(Vec::new()));
            let mut shell = Shell::new();
            shell.init().unwrap();
            shell.screen_stack.push(Box::new(TestLayout::new(
                "stack.wnd",
                false,
                events.clone(),
            )));
            shell.save_load_menu_layout = Some(Box::new(TestLayout::new(
                "save_load.wnd",
                false,
                events.clone(),
            )));
            shell.popup_replay_layout = Some(Box::new(TestLayout::new(
                "popup_replay.wnd",
                false,
                events.clone(),
            )));
            shell.options_layout = Some(Box::new(TestLayout::new(
                "options.wnd",
                false,
                events.clone(),
            )));
            shell.background = Some(Box::new(TestLayout::new(
                "background.wnd",
                false,
                events.clone(),
            )));
            shell.clear_background = true;
            shell.pending_push = true;
            shell.pending_pop = true;
            shell.pending_push_name = "Menus/MainMenu.wnd".to_string();
            shell.last_update = Instant::now() - shell.update_interval;

            WindowEventEffects::with_standalone(|effects| shell.reset_receiving(effects)).unwrap();

            assert_eq!(shell.get_screen_count(), 0);
            assert!(shell.save_load_menu_layout.is_some());
            assert!(shell.popup_replay_layout.is_some());
            assert!(shell.options_layout.is_some());
            assert!(shell.background.is_some());
            assert!(shell.clear_background);
            assert!(shell.pending_push);
            assert!(!shell.pending_pop);
            assert_eq!(shell.pending_push_name, "Menus/MainMenu.wnd");

            let event_log = events.borrow();
            assert!(event_log.iter().any(|event| event == "destroy:stack.wnd"));
            assert!(!event_log
                .iter()
                .any(|event| event == "destroy:save_load.wnd"));
            assert!(!event_log
                .iter()
                .any(|event| event == "destroy:popup_replay.wnd"));
            assert!(!event_log.iter().any(|event| event == "destroy:options.wnd"));
            assert!(!event_log
                .iter()
                .any(|event| event == "destroy:background.wnd"));
        }
    }

    #[test]
    fn test_push_hidden_top_completes_immediately_like_cpp() {
        if crate::gui::window_manager::resolve_window_script_path("Menus/MainMenu.wnd").is_err() {
            eprintln!("SKIP test_push_hidden_top_completes_immediately_like_cpp: retail assets missing");
            return;
        }
        crate::test_support::ensure_ambient_host();
        let test_owner = crate::gui::window_manager::WindowManagerOwner::new();
        { // was test_owner.with_scope

                let events = StdRc::new(StdRefCell::new(Vec::new()));
                let mut shell = Shell::new();
                shell.init().unwrap();
                shell.screen_stack.push(Box::new(TestLayout::new(
                    "hidden_top.wnd",
                    true,
                    events.clone(),
                )));

                shell.test_push("Menus/MainMenu.wnd", false).unwrap();

                assert_eq!(shell.get_screen_count(), 2);
                assert!(shell.pending_push_name.is_empty());
                assert!(!shell.pending_push);
                let event_log = events.borrow();
                assert!(
                    !event_log
                        .iter()
                        .any(|event| event == "shutdown:hidden_top.wnd"),
                    "hidden top should not run shutdown before immediate push completion"
                );
                assert!(
                    !event_log
                        .iter()
                        .any(|event| event == "hide:hidden_top.wnd:true"),
                    "C++ Shell::shutdownComplete() does not re-hide the current top during a pending push"
                );

        }
    }

    #[test]
    fn closing_the_only_score_screen_reveals_the_running_shell() {
        if crate::gui::window_manager::resolve_window_script_path("Menus/MainMenu.wnd").is_err() {
            eprintln!("SKIP closing_the_only_score_screen_reveals_the_running_shell: retail assets missing");
            return;
        }
        crate::test_support::ensure_ambient_host();
        let mut shell = Shell::new();
        shell.init().unwrap();
        shell.screen_stack.push(Box::new(TestLayout::new(
            "Menus/ScoreScreen.wnd",
            false,
            StdRc::new(StdRefCell::new(Vec::new())),
        )));
        shell.pending_pop = true;
        WindowEventEffects::with_standalone(|effects| {
            effects.menu_world = Some(crate::gui::campaign_launch_host_bridge::MenuWorldFacts {
                in_shell_game: true,
                ..Default::default()
            });
            shell.shutdown_complete(None, false, effects).unwrap();
        });
        assert_eq!(shell.top_filename(), Some("Menus/MainMenu.wnd"));
    }

    #[test]
    fn reset_destroys_each_screen_without_restarting_the_main_menu() {
        crate::test_support::ensure_ambient_host();
        let events = StdRc::new(StdRefCell::new(Vec::new()));
        let mut shell = Shell::new();
        shell.init().unwrap();
        for name in ["main.wnd", "replay.wnd"] {
            shell.screen_stack.push(Box::new(TestLayout::new(name, false, events.clone())));
        }
        WindowEventEffects::with_standalone(|effects| shell.reset_receiving(effects)).unwrap();
        assert_eq!(events.borrow().as_slice(), [
            "shutdown:replay.wnd", "destroy:replay.wnd",
            "shutdown:main.wnd", "destroy:main.wnd",
        ]);
    }

    #[test]
    fn test_pop_immediate_runs_shutdown_before_destroy() {
        crate::test_support::ensure_ambient_host();
        let test_owner = crate::gui::window_manager::WindowManagerOwner::new();
        { // was test_owner.with_scope
            let events = StdRc::new(StdRefCell::new(Vec::new()));
            let mut shell = Shell::new();
            shell.init().unwrap();
            shell.screen_stack.push(Box::new(TestLayout::new(
                "first.wnd",
                false,
                events.clone(),
            )));
            shell
                .screen_stack
                .push(Box::new(TestLayout::new("top.wnd", false, events.clone())));

            WindowEventEffects::with_standalone(|effects| shell.pop_immediate(effects)).unwrap();

            let event_log = events.borrow();
            let shutdown_index = event_log
                .iter()
                .position(|event| event == "shutdown:top.wnd")
                .unwrap();
            let destroy_index = event_log
                .iter()
                .position(|event| event == "destroy:top.wnd")
                .unwrap();
            assert!(shutdown_index < destroy_index);
            assert_eq!(event_log.last().unwrap(), "init:first.wnd");
            assert_eq!(shell.get_screen_count(), 1);
        }
    }
}
