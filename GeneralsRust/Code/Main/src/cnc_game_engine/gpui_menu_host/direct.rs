//! Manual two-player match setup. Both players choose the same installed
//! map and compare the displayed code before entering the normal LAN match.
use super::CnCGameEngine;
use crate::gpui_menu::lan::{LanAction, LanPhase, LanPlayer};
use game_client::gui::{
    lan_setup::LanSetup,
    skirmish_setup::{PLAYERTEMPLATE_RANDOM, SlotState},
};
use game_network::utils::NetworkUtils;
use std::net::{IpAddr, Ipv4Addr};

fn roster(local: Ipv4Addr, other: Ipv4Addr) -> Result<[Ipv4Addr; 2], &'static str> {
    if local.is_loopback()
        || local == other
        || other.is_loopback()
        || other.is_unspecified()
        || other.is_multicast()
        || other.is_broadcast()
    {
        return Err("Enter the other computer’s LAN address.");
    }
    let mut peers = [local, other];
    peers.sort();
    Ok(peers)
}

fn match_code(peers: [Ipv4Addr; 2], path: &str, crc: u32) -> u32 {
    // Installed archives may differ in case or path separator.
    let mut code = crc ^ 0x811c9dc5;
    for byte in peers
        .into_iter()
        .flat_map(|ip| ip.octets())
        .chain(super::lan::backend::key(path).bytes())
    {
        code = (code ^ u32::from(byte)).wrapping_mul(16777619);
    }
    (code & 0x7fff_ffff).max(1)
}

fn pair_setup(local: Ipv4Addr, peers: [Ipv4Addr; 2], path: &str, crc: u32) -> LanSetup {
    let mut setup = LanSetup::default();
    setup.set_selected_map(path.to_owned());
    let info = setup.game_info_mut();
    info.enter_game();
    info.set_local_ip(u32::from(local));
    info.set_map(path.to_owned());
    info.set_map_crc(crc);
    info.set_seed(match_code(peers, path, crc) as i32);
    for (i, ip) in peers.into_iter().enumerate() {
        let slot = info.get_slot_mut(i).expect("two human slots");
        slot.set_state(
            SlotState::Player,
            format!("Player {}", i + 1),
            u32::from(ip),
        );
        slot.set_map_availability(true);
        slot.set_color(i as i32);
        slot.set_team_number(-1);
        slot.set_player_template(PLAYERTEMPLATE_RANDOM);
    }
    info.start_game(0);
    setup
}

impl CnCGameEngine {
    pub(super) fn handle_direct(&mut self, action: &LanAction) -> Result<(), String> {
        let Some(host) = self.application.gpui_menu.as_mut() else {
            return Ok(());
        };
        let Some(screen) = host.lan.screen.as_mut() else {
            return Ok(());
        };
        if let LanAction::Direct { address } = action {
            screen.address = address.clone();
        }
        let Some(IpAddr::V4(local)) = NetworkUtils::get_local_ip() else {
            screen.status = "No local IPv4 address found.".into();
            return Ok(());
        };
        let Ok(peer) = screen.address.parse::<Ipv4Addr>() else {
            return Ok(());
        };
        let peers = match roster(local, peer) {
            Ok(pair) if !NetworkUtils::get_all_local_ips().contains(&IpAddr::V4(peer)) => pair,
            _ => {
                screen.status = "Enter the other computer’s LAN address.".into();
                return Ok(());
            }
        };
        let index = match action {
            LanAction::Direct { .. } => 0,
            LanAction::SelectMap(i) => *i,
            LanAction::Start => screen.map.ok_or("Select a map first")?,
            _ => return Ok(()),
        };
        let Some(map) = host.lan.maps.get(index) else {
            return Ok(());
        };
        let code = match_code(peers, &map.path, map.crc);
        let status = format!("Your IP  {local}    ·    Match code  {code:08X}");
        if matches!(action, LanAction::Start) && host.lan.direct_code == Some(code) {
            let setup = pair_setup(local, peers, &map.path, map.crc);
            match self.launch_lan(setup) {
                Ok(()) => {
                    if let Some(host) = self.application.gpui_menu.as_mut() {
                        host.lan = Default::default();
                    }
                }
                Err(error) => {
                    if let Some(screen) =
                        self.application.gpui_menu.as_mut().and_then(|h| h.lan.screen.as_mut())
                    {
                        screen.status = error;
                    }
                }
            }
            return Ok(());
        }
        host.lan.direct_code = Some(code);
        screen.phase = LanPhase::Direct;
        screen.map = Some(index);
        screen.can_start = true;
        screen.status = status;
        screen.players = peers
            .into_iter()
            .enumerate()
            .map(|(i, ip)| LanPlayer {
                name: format!("Player {}   ·   {ip}", i + 1),
                local: ip == local,
                ready: false,
            })
            .collect();
        self.refresh_lan_preview();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn direct_peers_agree_on_player_order_map_and_seed() {
        let a = Ipv4Addr::new(192, 168, 1, 17);
        let b = Ipv4Addr::new(192, 168, 1, 3);
        let peers = roster(a, b).unwrap();
        assert_eq!(peers, roster(b, a).unwrap());
        assert!(roster(a, a).is_err());
        assert!(roster(a, Ipv4Addr::LOCALHOST).is_err());
        assert_eq!(
            match_code(peers, "Maps\\A.map", 42),
            match_code(peers, "maps/a.map", 42)
        );
        assert_ne!(
            match_code(peers, "maps/a.map", 42),
            match_code(peers, "maps/a.map", 43)
        );
        let left = pair_setup(a, peers, "maps/a.map", 42);
        let right = pair_setup(b, peers, "maps/a.map", 42);
        assert_eq!(left.game_info().get_local_slot_num(), 1);
        assert_eq!(right.game_info().get_local_slot_num(), 0);
        assert_eq!(left.game_info().get_num_players(), 2);
        for i in 0..2 {
            assert_eq!(
                left.game_info().get_slot(i).unwrap().get_ip(),
                right.game_info().get_slot(i).unwrap().get_ip()
            );
        }
    }
}
