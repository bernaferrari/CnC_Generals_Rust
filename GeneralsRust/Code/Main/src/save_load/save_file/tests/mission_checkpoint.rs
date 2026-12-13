use super::*;

use game_client::core::game_client::ClientInputAuthority;
use game_client::core::GameClient;
use game_client::gui::callbacks::score_screen::ScoreScreenAcademySnapshot;
use game_client::gui::campaign_launch_host_bridge::{MenuWorldFacts, ShellMapSettings};
use game_client::system::SubsystemInterface;
use game_engine::common::ini::ini_campaign::CampaignStore;
use game_engine::common::{common_services::CommonServicesScope, ini};
use std::time::Duration;

const FIRST: &str = "Maps\\MD_USA01\\MD_USA01.map";
const NEXT: &str = "Maps\\MD_USA02\\MD_USA02.map";
const CONTINUE: &str = "ScoreScreen.wnd:ButtonContinue";
const SAVED: &str = "ScoreScreen.wnd:StaticTextGameSaveComplete";

#[test]
fn concurrent_numbered_checkpoints_preserve_every_slot() {
    let root = tempfile::tempdir().unwrap();
    let directory = root.path();
    let occupied = directory.join("00000000.sav");
    std::fs::write(&occupied, b"existing checkpoint").unwrap();
    let start = std::sync::Barrier::new(4);

    std::thread::scope(|scope| {
        for player in 1_u8..=4 {
            let start = &start;
            scope.spawn(move || {
                let manager = SaveFileManager::with_save_directory(directory);
                let mut destination = directory.to_path_buf();
                let bytes = [player; 2048];
                start.wait();
                manager.publish_numbered_checkpoint(&bytes, &mut destination).unwrap();
                assert_eq!(std::fs::read(destination).unwrap(), bytes);
            });
        }
    });

    assert_eq!(std::fs::read(occupied).unwrap(), b"existing checkpoint");
    let mut players = (1..=4)
        .map(|slot| std::fs::read(directory.join(format!("{slot:08}.sav"))).unwrap()[0])
        .collect::<Vec<_>>();
    players.sort_unstable();
    assert_eq!(players, [1, 2, 3, 4]);
    assert_eq!(std::fs::read_dir(directory).unwrap().count(), 5);
}

fn load_campaigns() -> CampaignStore {
    let archive = crate::fixture_content::retail_zero_hour_big_archive("INIZH.big");
    let mut files = crate::assets::archive::ArchiveFileSystem::new();
    files.set_local_search_roots(Vec::new());
    files.load_big_file(archive).expect("mount retail INIZH.big");
    let bytes = files
        .read_optional_definition_source("Data/INI/Campaign.ini")
        .unwrap()
        .expect("retail Campaign.ini");
    CampaignStore::from_ini_text(&String::from_utf8(bytes).unwrap()).unwrap()
}

fn mount_nonfinal_score(definitions: &CampaignStore, rank_points: i32) -> (GameClient, GameLogic) {
    let mut client =
        GameClient::new_with_input_authority(ClientInputAuthority::NativeHosted).unwrap();
    client.mark_initialized_with_campaign_definitions(definitions);
    let mut windows = crate::assets::archive::ArchiveFileSystem::new();
    windows.set_local_search_roots(Vec::new());
    let archive = crate::fixture_content::retail_zero_hour_big_archive("WindowZH.big");
    windows.load_big_file(archive).expect("mount retail WindowZH.big");
    let windows = std::cell::RefCell::new(windows);
    client.window_manager_owner().with_manager(|manager| {
        manager.bind_layout_source(move |path| {
            let bytes = windows
                .borrow_mut()
                .open_file_sync(path)
                .map_err(|error| format!("read retail {path}: {error}"))?;
            String::from_utf8(bytes)
                .map(Some)
                .map_err(|error| format!("{path}: {error}"))
        });
    });
    client.configure_shell_map(ShellMapSettings {
        enabled: false,
        ..ShellMapSettings::default()
    });
    let facts = MenuWorldFacts::default();
    client.with_window_event_effects(Some(facts), |_| {});
    let campaign = client.campaign_manager_mut();
    campaign.set_campaign("usa");
    campaign.set_victorious(true);
    assert_eq!(campaign.get_current_map().as_deref(), Some(FIRST));
    assert_eq!(campaign.get_next_mission().unwrap().map_name, NEXT);

    let mut outgoing = GameLogic::new();
    let mut player = Player::new(3, Team::USA, "Local", true);
    player.skill_points = rank_points;
    outgoing.add_player(player);
    assert!(outgoing.select_local_player(Some(3)));
    let roster = outgoing.score_screen_player_roster();
    assert!(roster
        .iter()
        .any(|player| player.is_local && player.rank_points == rank_points));

    client
        .with_receiving_shell(Some(facts), |shell, effects| {
            shell.init().unwrap();
            shell.push("Menus/MainMenu.wnd", false, effects).unwrap();
        })
        .expect("receiving Shell");
    client
        .with_receiving_shell(Some(facts), |shell, effects| {
            shell.hide_with_effects(true, effects);
        })
        .expect("receiving Shell");
    client
        .with_receiving_shell(Some(facts), |shell, effects| {
            assert!(shell.top().unwrap().is_hidden());
            shell
                .push_score_screen(
                    ScoreScreenAcademySnapshot {
                        end_frame: 900,
                        advice: Default::default(),
                        show_advice: false,
                        player_roster: Some(roster),
                        is_single_player: Some(true),
                        is_skirmish: Some(false),
                        session_difficulty: Some(2),
                        skirmish_outcome: None,
                        replay_multiplayer: None,
                        map_name: String::new(),
                        recorded_replay: None,
                    },
                    false,
                    effects,
                )
                .expect("mounted retail ScoreScreen WND");
            shell.show_shell(false, effects).unwrap();
        })
        .expect("receiving Shell");
    client.take_menu_host_requests();
    (client, outgoing)
}

fn init_isolated_score_services(root: &Path) {
    ini::ini_game_data::init_global_data();
    ini::get_global_data()
        .unwrap()
        .write()
        .set_path_user_data(root.to_string_lossy().into_owned());
    game_engine::System::SaveGame::init_game_state(root.join("legacy"));
}

fn post_draw(client: &mut GameClient, world: &GameLogic) {
    world.with_own_services(|| {
        client
            .update_post_draw_ui(Some(MenuWorldFacts::default()), None, None)
            .unwrap();
    });
}

fn hidden(client: &GameClient, name: &str) -> bool {
    client
        .window_manager_owner_ref()
        .with_manager_ref(|manager| {
            manager
                .find_window_by_name(name)
                .unwrap_or_else(|| panic!("retail widget {name}"))
                .borrow()
                .is_hidden()
        })
}

#[test]
#[ignore = "requires mounted Zero Hour Campaign.ini and retail WNDs"]
fn mounted_nonfinal_score_waits_on_receiving_checkpoint() {
    let _common = CommonServicesScope::new();
    let _main = crate::main_services::MainServicesScope::new();
    let root = tempfile::tempdir().unwrap();
    init_isolated_score_services(root.path());
    let campaigns = load_campaigns();
    let (mut client, client_world) = mount_nonfinal_score(&campaigns, 13);
    // Shell owns a 33 ms update cadence.
    std::thread::sleep(Duration::from_millis(40));
    post_draw(&mut client, &client_world);
    assert_eq!(
        client.campaign_manager().get_current_map().as_deref(),
        Some(NEXT)
    );
    assert!(
        client.has_menu_host_requests(),
        "nonfinal ScoreScreen wrote through Common instead of requesting Main's save owner",
    );
    assert!(!root.path().join("legacy/00000000.sav").exists());
    assert!(hidden(&client, CONTINUE));
    assert!(hidden(&client, SAVED));
}

#[test]
#[ignore = "requires mounted Zero Hour Campaign.ini and retail WNDs"]
fn mounted_nonfinal_score_persists_next_campaign_mission_before_continue() {
    use game_client::gui::callbacks::score_screen::complete_mission_checkpoint;
    use game_client::gui::campaign_launch_host_bridge::{
        MenuHostRequest, MenuLaunchSource, WndMenuCompletion,
    };

    let _common = CommonServicesScope::new();
    let _main = crate::main_services::MainServicesScope::new();
    let root = tempfile::tempdir().unwrap();
    init_isolated_score_services(root.path());
    let campaigns = load_campaigns();
    let facts = MenuWorldFacts::default();
    let (mut source, source_world) = mount_nonfinal_score(&campaigns, 13);
    let (mut peer, peer_world) = mount_nonfinal_score(&campaigns, 29);
    std::thread::sleep(Duration::from_millis(40));
    post_draw(&mut source, &source_world);
    post_draw(&mut peer, &peer_world);
    let [
        (
            MenuHostRequest::SaveCampaignCheckpoint(checkpoint),
            Some(WndMenuCompletion::CampaignCheckpoint { parent }),
        ),
    ]: [_; 1] = source
        .take_menu_host_requests()
        .into_iter()
        .map(|request| request.into_parts())
        .collect::<Vec<_>>()
        .try_into()
        .expect("one mission save request")
    else {
        panic!("retail post-draw did not request its mission checkpoint");
    };
    assert_eq!(checkpoint.next_map, NEXT);
    assert_eq!(checkpoint.state.rank_points, 13);
    assert_eq!(checkpoint.state.difficulty, 2);
    assert!(hidden(&source, CONTINUE));
    assert!(!source.with_window_event_effects(Some(facts), |effects| {
        game_client::gui::dispatch_os_click_named_window(CONTINUE, effects)
    }));

    let manager = SaveFileManager::with_save_directory(root.path().join("receiving"));
    std::fs::create_dir_all(manager.save_directory()).unwrap();
    let occupied = manager.get_save_path("00000000");
    std::fs::write(&occupied, b"previous checkpoint").unwrap();
    let (path, result) = manager.save_campaign_checkpoint(
        &checkpoint.next_map,
        &checkpoint.description,
        &checkpoint.state,
    );
    result.unwrap();
    assert_eq!(path, manager.get_save_path("00000001"));
    assert_eq!(std::fs::read(occupied).unwrap(), b"previous checkpoint");
    let bytes = std::fs::read(path).unwrap();
    assert_eq!(
        &bytes[..VERSIONED_SAVE_MAGIC.len()],
        VERSIONED_SAVE_MAGIC,
        "mission checkpoints use the versioned archive container"
    );
    let checkpoint_archive = decode_versioned_archive(&bytes);
    assert_eq!(
        checkpoint_archive.save_info.save_type,
        SaveFileType::Mission
    );
    assert!(checkpoint_archive.campaign_state.is_some());
    let saved = manager.load_game_snapshot("00000001").unwrap();
    assert_eq!(saved.save_info.save_type, SaveFileType::Mission);
    assert_eq!(saved.save_info.map_name, NEXT);
    assert_eq!(saved.save_info.mission_number, Some(1));
    assert_eq!(saved.save_info.difficulty, GameDifficulty::Hard);
    assert_eq!(saved.save_info.description, checkpoint.description);
    assert!(saved.snapshot.objects.is_empty());
    let state = saved
        .campaign_state
        .expect("restorable CampaignManager Xfer");
    assert_eq!(state.campaign, checkpoint.state.campaign);
    assert_eq!(state.mission, checkpoint.state.mission);
    assert_eq!(state.rank_points, 13);

    peer.with_window_event_effects(Some(facts), |effects| {
        complete_mission_checkpoint(&parent, true, effects)
    });
    assert!(hidden(&peer, CONTINUE));
    assert_eq!(
        peer.campaign_manager()
            .capture_logic_chunk_state()
            .rank_points,
        29
    );
    let [
        (
            MenuHostRequest::SaveCampaignCheckpoint(peer_checkpoint),
            Some(WndMenuCompletion::CampaignCheckpoint {
                parent: peer_parent,
            }),
        ),
    ]: [_; 1] = peer
        .take_menu_host_requests()
        .into_iter()
        .map(|request| request.into_parts())
        .collect::<Vec<_>>()
        .try_into()
        .expect("one peer mission save request")
    else {
        panic!("peer post-draw did not request its mission checkpoint");
    };
    let unavailable = root.path().join("unavailable");
    std::fs::write(&unavailable, b"unrelated receiving file").unwrap();
    let rejected = SaveFileManager::with_save_directory(&unavailable);
    let (attempt, result) = rejected.save_campaign_checkpoint(
        &peer_checkpoint.next_map,
        &peer_checkpoint.description,
        &peer_checkpoint.state,
    );
    assert_eq!(attempt, unavailable);
    assert!(result.is_err());
    assert_eq!(
        std::fs::read(unavailable).unwrap(),
        b"unrelated receiving file"
    );
    peer.with_window_event_effects(Some(facts), |effects| {
        complete_mission_checkpoint(&peer_parent, result.is_ok(), effects)
    });
    assert!(!hidden(&peer, CONTINUE));
    assert!(hidden(&peer, SAVED));
    assert!(hidden(&source, CONTINUE));
    source.with_window_event_effects(Some(facts), |effects| {
        complete_mission_checkpoint(&parent, true, effects)
    });
    assert!(!hidden(&source, CONTINUE));
    assert!(!hidden(&source, SAVED));
    std::thread::sleep(Duration::from_millis(40));
    post_draw(&mut source, &source_world);
    assert!(
        !source.has_menu_host_requests(),
        "checkpoint requested twice"
    );

    assert!(source.with_window_event_effects(Some(facts), |effects| {
        game_client::gui::dispatch_os_click_named_window(CONTINUE, effects)
    }));
    let [
        (
            MenuHostRequest::StartCampaign {
                descriptor,
                clear_previous: false,
                source: MenuLaunchSource::ScoreScreen,
                ..
            },
            None,
        ),
        (MenuHostRequest::SetCursorVisibility(true), None),
    ]: [_; 2] = source
        .take_menu_host_requests()
        .into_iter()
        .map(|request| request.into_parts())
        .collect::<Vec<_>>()
        .try_into()
        .expect("one continuation followed by a cursor update")
    else {
        panic!("retail Continue did not queue the next mission");
    };
    assert_eq!(descriptor.map_name, NEXT);
    // CampaignManager.h deliberately returns zero for the next battle's
    // starting rank. The checkpoint still retains the prior player's rank.
    assert_eq!(descriptor.rank_points, 0);
    assert_eq!(descriptor.difficulty_code, 2);
    assert!(!manager.save_exists("00000002"));
}
