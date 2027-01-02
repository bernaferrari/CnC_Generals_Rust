//! Supply-center / warehouse lookups routed through the controlling player's
//! owned [`ResourceGatheringManager`].
//!
//! # Source
//! `GeneralsMD/Code/GameEngine/Source/Common/RTS/ResourceGatheringManager.cpp`
//! and `Include/Common/ResourceGatheringManager.h`, including the
//! `TheActionManager->canTransferSuppliesAt` and dock-clearance gates inside
//! `computeRelativeCost`.
//!
//! # Ownership
//! C++ keeps one manager per `Player`. Rust does the same: these free functions
//! resolve the object's controlling player and mutate that player's manager.
//! There is no process-wide resource service.



#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::Player;
    use std::sync::{Arc, Barrier, Mutex, RwLock};
    use std::thread;

    #[test]
    fn parallel_players_keep_independent_supply_lists() {
        let barrier = Arc::new(Barrier::new(2));
        let results = Arc::new(Mutex::new(Vec::new()));
        let mut handles = Vec::new();
        for (index, center_id) in [(0i32, 100u32), (1, 101)] {
            let barrier = Arc::clone(&barrier);
            let results = Arc::clone(&results);
            handles.push(thread::spawn(move || {
                let player = Arc::new(RwLock::new(Player::new(index)));
                player.write().unwrap().init_from_dict_defaults();
                barrier.wait();
                {
                    let mut guard = player.write().unwrap();
                    let mgr = guard.get_resource_manager_mut().expect("manager");
                    mgr.add_supply_center(center_id);
                    mgr.add_supply_warehouse(center_id + 100);
                }
                barrier.wait();
                let centers = player
                    .read()
                    .unwrap()
                    .get_resource_manager()
                    .unwrap()
                    .get_supply_centers()
                    .to_vec();
                results.lock().unwrap().push((index, centers));
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        let mut got = results.lock().unwrap();
        got.sort_by_key(|(i, _)| *i);
        assert_eq!(got[0].1, vec![100]);
        assert_eq!(got[1].1, vec![101]);
        assert_ne!(got[0].1, got[1].1);
    }
}
