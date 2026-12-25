// GameMain.rs
// The main entry point for the game
// Author: Converted from Michael S. Booth's C++ implementation, April 2001

use std::env;

use log::{error, info};

use crate::common::game_engine::{clear_game_engine, create_game_engine, set_game_engine};

struct GameEngineLifecycleGuard;

impl Drop for GameEngineLifecycleGuard {
    fn drop(&mut self) {
        clear_game_engine();
    }
}

/// Runs the game with owned command-line arguments.
///
/// The number of arguments is derived from the vector; no independent count or
/// C pointer array is accepted. The future owns the strings even before it is
/// first polled.
///
/// Raw C arguments cannot be passed to the safe entry point:
///
/// ```compile_fail
/// use game_engine::common::game_main::game_main;
/// let _future = game_main(1, std::ptr::null_mut());
/// ```
///
/// Nor can a count be supplied separately from the owned arguments:
///
/// ```compile_fail
/// use game_engine::common::game_main::game_main;
/// let _future = game_main(100, vec!["generals".to_owned()]);
/// ```
pub async fn game_main(
    args: Vec<String>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    info!(
        "GameMain: Starting Command & Conquer Generals Zero Hour - Rust Edition (argc={})",
        args.len()
    );

    info!("GameMain: Arguments: {:?}", args);

    // Initialize the game engine using factory function (matching C++ CreateGameEngine()).
    // The global slot mirrors TheGameEngine in the original C++ startup path.
    let the_game_engine = set_game_engine(create_game_engine());
    let _engine_lifecycle_guard = GameEngineLifecycleGuard;

    // Initialize the engine with command line arguments (matching C++ TheGameEngine->init())
    let init_result = {
        let mut game_engine = the_game_engine.lock();
        game_engine.init(args).await
    };
    match init_result {
        Ok(()) => {
            info!("GameMain: Engine initialization completed successfully");
        }
        Err(e) => {
            error!("GameMain: Engine initialization failed: {}", e);
            return Err(Box::new(e));
        }
    }

    // Run the main game loop (matching C++ TheGameEngine->execute())
    let execute_result = {
        let mut game_engine = the_game_engine.lock();
        game_engine.execute().await
    };
    match execute_result {
        Ok(()) => {
            info!("GameMain: Game execution completed normally");
        }
        Err(e) => {
            error!("GameMain: Game execution failed: {}", e);
            return Err(Box::new(e));
        }
    }

    // Engine shutdown is handled automatically by the execute() method
    // (matching C++ delete TheGameEngine; TheGameEngine = NULL;)
    info!("GameMain: Completed successfully");

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::common_services::CommonServicesScope;
    use crate::common::game_engine::{clear_game_engine, get_game_engine};

    #[test]
    fn test_game_engine_global_slot_can_be_cleared() {
        match crate::test_process::run_bounded(
            module_path!(),
            "test_game_engine_global_slot_can_be_cleared",
        ) {
            crate::test_process::TestProcess::ParentVerified => return,
            crate::test_process::TestProcess::Child => {}
        }
        let _scope = CommonServicesScope::new();
        clear_game_engine();
        let _engine = crate::common::game_engine::set_game_engine(create_game_engine());
        assert!(get_game_engine().is_some());
        clear_game_engine();
        assert!(get_game_engine().is_none());
    }
}
