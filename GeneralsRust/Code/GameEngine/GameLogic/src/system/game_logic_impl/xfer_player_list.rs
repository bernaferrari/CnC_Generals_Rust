/// Explicit fixture for the original PlayerList v1 save layout.
#[cfg(test)]
fn xfer_player_list_runtime_state(
    players: &RwLock<crate::player::PlayerList>,
    xfer: &mut dyn Xfer,
) -> Result<(), XferStatus> {
    use game_engine::common::system::snapshot::Snapshotable;

    let current_version: XferVersion = 1;
    let mut version = current_version;
    xfer.xfer_version(&mut version, current_version)?;

    // Drop the list lock before Player::xfer — rank/local-player queries re-enter the list.
    let player_arcs = {
        let list_guard = players.read().map_err(|_| XferStatus::InvalidData)?;
        let mut player_count = list_guard.get_player_count() as i32;
        xfer.xfer_int(&mut player_count)?;

        if player_count != list_guard.get_player_count() as i32 {
            return Err(XferStatus::InvalidData);
        }

        (0..player_count.max(0))
            .map(|idx| {
                list_guard
                    .get_player(idx)
                    .cloned()
                    .ok_or(XferStatus::InvalidData)
            })
            .collect::<Result<Vec<_>, _>>()?
    };

    for player_arc in player_arcs {
        let mut player = player_arc.write().map_err(|_| XferStatus::InvalidData)?;
        let mut bridge = CommonXferBridge { inner: xfer };
        Snapshotable::xfer(&mut *player, &mut bridge).map_err(|_| XferStatus::InvalidData)?;
    }

    Ok(())
}
