//! # GameClient Binary Entry Point
//!
//! Main executable for the Command & Conquer Generals Zero Hour GameClient

use game_client_rust::GameClientResult;
use game_client_rust::core::GameClient;
use game_engine::common::common_services::{CommonServices, with_common_services};
use std::sync::Arc;

fn main() -> GameClientResult<()> {
    // Initialize logging
    env_logger::init();

    println!(
        "Command & Conquer Generals Zero Hour - GameClient Rust v{}",
        game_client_rust::VERSION
    );

    let services = Arc::new(CommonServices::new());
    with_common_services(&services, || {
        game_client_rust::init()?;

        let _client = GameClient::new()?;
        println!("GameClient created successfully");

        Ok(())
    })
}
