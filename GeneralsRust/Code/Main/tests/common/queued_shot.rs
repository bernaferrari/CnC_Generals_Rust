//! Instant and delayed projectileless shots use the same XP and damage FX pipeline.
#[path = "queued_damage_fx.rs"]
mod queued_damage_fx;
#[path = "weapon_volley.rs"]
mod weapon_volley;

use generals_main::game_logic::{GameLogic, ObjectId, Player, Team};
pub use weapon_volley::WIND_UP_MS;

// The shot is accepted at frame 100, ten units from its target at one unit per
// logic frame. Weapon.cpp uses REAL_TO_INT_CEIL, whose f32 almost-one addition
// rounds the exact quotient of 10 to 11 in the original engine's FP mode.
pub const FINITE_SHOT_DUE_FRAME: u64 = 111;

pub struct Fixture {
    pub world: GameLogic,
    pub shooters: Vec<ObjectId>,
    pub victim: ObjectId,
    pub intended: ObjectId,
    pub sink: Option<ObjectId>,
    pub rows: String,
}

pub fn setup(
    label: &str,
    rows: &str,
    weapon_source: &str,
    radius: f32,
) -> GameLogic {
    let damage_fx_source = format!(
        r#"
DamageFX {rows}
 VeterancyMajorFX = REGULAR SMALL_ARMS FX_{rows}_Regular
 VeterancyMajorFX = VETERAN SMALL_ARMS FX_{rows}_Veteran
 VeterancyMajorFX = ELITE SMALL_ARMS FX_{rows}_Elite
 VeterancyAmountForMajorFX = REGULAR SMALL_ARMS 0
 VeterancyAmountForMajorFX = VETERAN SMALL_ARMS 0
 VeterancyAmountForMajorFX = ELITE SMALL_ARMS 0
 VeterancyThrottleTime = REGULAR SMALL_ARMS 100
 VeterancyThrottleTime = VETERAN SMALL_ARMS 500
 VeterancyThrottleTime = ELITE SMALL_ARMS 900
End
FXList FX_{rows}_Regular
 Sound
  Name = Sound_{rows}_Regular
 End
End
FXList FX_{rows}_Veteran
 Sound
  Name = Sound_{rows}_Veteran
 End
End
FXList FX_{rows}_Elite
 Sound
  Name = Sound_{rows}_Elite
 End
End
"#
    );
    let mut world = GameLogic::new();
    let weapon = queued_damage_fx::parse_weapon_source(weapon_source);
    assert_eq!(weapon.1.clip_size, 8);
    assert_eq!(weapon.1.pre_attack_delay, 1);
    assert!(weapon.1.projectile_name.eq_ignore_ascii_case("NONE"));
    assert_eq!(weapon.1.primary_damage_radius, radius);
    world.admit_receiving_weapon_snapshot(vec![weapon]).unwrap();
    world.admit_damage_fx_source(&damage_fx_source).unwrap();
    queued_damage_fx::admit_fx_lists(&mut world, &damage_fx_source, rows);
    for (id, team) in [(0, Team::USA), (1, Team::China)] {
        let mut player = Player::new(id, team, label, id == 0);
        player.alliance_team = id as i32;
        player.is_alive = true;
        world.add_player(player);
    }
    world
}

impl Fixture {
    pub fn queue(mut self) -> Self {
        self.world.set_current_frame(99);
        weapon_volley::queue_attack(&mut self.world, &self.shooters, self.intended);
        self
    }

    pub fn accept(&mut self) {
        weapon_volley::assert_first_volley(&mut self.world, &self.shooters);
    }

    pub fn xp(&self) -> f32 {
        weapon_volley::total_xp(&self.world, &self.shooters)
    }

    /// Sounds of the damage effects that played since the last call, in order.
    pub fn take_fx(&mut self) -> Vec<String> {
        queued_damage_fx::take_sounds(&mut self.world, &self.rows)
    }

    pub fn expect_fx(&mut self, level: &str) {
        assert_eq!(self.take_fx(), [format!("Sound_{}_{level}", self.rows)]);
    }

    pub fn no_repeat(&mut self) {
        let xp = self.xp();
        let sink_xp = self
            .sink
            .map(|id| self.world.host_objects()[&id].veterancy.experience.current);
        self.world.update();
        assert_eq!(self.xp(), xp);
        assert_eq!(
            self.sink
                .map(|id| self.world.host_objects()[&id].veterancy.experience.current),
            sink_xp
        );
        assert!(self.take_fx().is_empty());
    }
}
