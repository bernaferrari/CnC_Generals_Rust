#![cfg(feature = "internal")]
/*
**  Command & Conquer Generals Zero Hour(tm)
**  Copyright 2025 Electronic Arts Inc.
*/

//! Integration tests for Common component features

extern crate game_engine as ge;

use ge::common::*;

#[test]
fn test_global_data_comprehensive() {
    let mut global = global_data::GlobalData::default();

    // C++ GlobalData.cpp:578,589,801: constructor values precede GameData.ini.
    assert!(!global.terrain.use_trees);
    assert_eq!(global.display.max_shell_screens, 0);
    assert_eq!(global.camera.camera_height, 0.0);

    // Test time of day
    assert!(global.set_time_of_day(global_data::TimeOfDay::Night));
    assert_eq!(global.lighting.time_of_day, global_data::TimeOfDay::Night);

    // Test overrides
    global.set_override("test_key", global_data::GlobalValue::Int(42));
    assert_eq!(
        global.get_override("test_key"),
        Some(&global_data::GlobalValue::Int(42))
    );

    // C++ GlobalData.cpp:1129-1133: init does not replace loaded state.
    global.init();
    assert_eq!(
        global.get_override("test_key"),
        Some(&global_data::GlobalValue::Int(42))
    );
    assert_eq!(global.lighting.time_of_day, global_data::TimeOfDay::Night);
    global.clear_override("test_key");
    assert!(global.get_override("test_key").is_none());
}

#[test]
fn test_preferences_skirmish() {
    let mut prefs = preferences::SkirmishPreferences::new();

    // Test defaults
    assert_eq!(prefs.num_ai_opponents, 1);
    assert_eq!(prefs.player_faction, "USA");

    // Test modification
    prefs.num_ai_opponents = 3;
    prefs.player_faction = String::from("China");

    // Test save/load
    let saved = prefs.save();
    let mut loaded = preferences::SkirmishPreferences::new();
    loaded.load(saved);

    assert_eq!(loaded.num_ai_opponents, 3);
    assert_eq!(loaded.player_faction, "China");
}

#[test]
fn test_threading_thread_pool() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use threading::ThreadPool;

    let pool = ThreadPool::new(4);
    let counter = Arc::new(AtomicUsize::new(0));

    for _ in 0..20 {
        let counter = Arc::clone(&counter);
        pool.execute(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        });
    }

    pool.shutdown();
    assert_eq!(counter.load(Ordering::SeqCst), 20);
}

#[test]
fn test_os_display_modes() {
    let mode = os_display::DisplayMode::new(1920, 1080, 32, 60);
    assert_eq!(mode.width, 1920);
    assert_eq!(mode.height, 1080);
    assert_eq!(mode.aspect_ratio(), 16.0 / 9.0);

    let mode_4_3 = os_display::DisplayMode::new(1024, 768, 32, 60);
    assert_eq!(mode_4_3.aspect_ratio(), 4.0 / 3.0);
}

