//! Superweapon countdown strip: owned special-power timers reach the drawn HUD.
use super::*;

const SW_POWER_NAME: &str = "SWHudChainScudStorm";

/// The production Main object/player owner freezes PublicTimer values into
/// the receiving HUD. No Core registry or shared UI setup owns this scenario.
#[test]
fn superweapon_object_produces_counting_down_strip_entry_that_hits_ready() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{SpecialPowerModuleKind, SpecialPowerModuleMetadata};
    use crate::presentation_frame::PresentationFrame;
    let power = SpecialPowerType::ScudStorm;
    let mut logic = GameLogic::new();
    let mut player = Player::new(0, Team::GLA, "GLA", true);
    player.apply_faction_intrinsic_sciences();
    logic.add_player(player);
    let mut template = ThingTemplate::new("OwnedScudTimer");
    template.set_health(4000.0);
    template
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSSuperweapon);
    template
        .powers.special_power_modules
        .push(SpecialPowerModuleMetadata {
            source_index: 0,
            module_tag: Some("ModuleTag_Superweapon".into()),
            module_kind: SpecialPowerModuleKind::OclSpecialPower,
            special_power_template: SW_POWER_NAME.into(),
            special_power_template_id: 1,
            command_power: Some(power.clone()),
            reload_time_frames: 150,
            required_science: None,
            public_timer: true,
            shared_n_sync: true,
            shortcut_power: false,
            update_module_starts_attack: false,
            starts_paused: false,
            scripted_special_power_only: false,
            cash_bounty: None,
            reference_object: None,
});
    logic.definitions.templates.insert("OwnedScudTimer".into(), template);
    let id = logic
        .create_object_for_player("OwnedScudTimer", 0, glam::Vec3::ZERO)
        .unwrap();
    logic.get_player_mut(0).unwrap().authored_special_power_timers.insert(SW_POWER_NAME.to_ascii_lowercase(), 5.0);
    let mut hud = crate::ui::GameHUD::new();
    for (elapsed, remaining, ready) in
        [(2.0, 3.0, false), (2.0, 1.0, false), (4.0 / 3.0, 0.0, true)]
    {
        logic.tick_shared_special_power_timers(elapsed);
        let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        let row = frame
            .superweapon_timers()
            .iter()
            .find(|row| row.template_name == SW_POWER_NAME)
            .unwrap();
        assert!((row.remaining - remaining).abs() < 0.001);
        assert_eq!(row.ready, ready);
        assert_eq!(row.recharge_time, 5.0);
        frame.apply_to_game_hud(&mut hud);
        let drawn = hud
            .presentation_superweapon_timers()
            .iter()
            .find(|row| row.template_name == SW_POWER_NAME)
            .unwrap();
        assert!((drawn.remaining - remaining).abs() < 0.001);
        assert_eq!(drawn.ready, ready);
        assert!(drawn.unlocked);
        assert!(logic.host_object(id).unwrap().is_alive());
    }
}
