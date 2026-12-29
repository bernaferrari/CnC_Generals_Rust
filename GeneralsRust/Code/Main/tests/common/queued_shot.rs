//! Instant and delayed projectileless shots use the same XP and damage FX pipeline.
#[path = "queued_damage_fx.rs"]
mod queued_damage_fx;
#[path = "weapon_volley.rs"]
mod weapon_volley;

use generals_main::game_logic::{GameLogic, ObjectId, Player, Team};
use queued_damage_fx::Observation;
use std::sync::mpsc::Receiver;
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
    pub fx: Receiver<Observation>,
}

pub fn setup(
    label: &str,
    rows: &str,
    weapon_source: &str,
    radius: f32,
) -> (GameLogic, Receiver<Observation>) {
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
    let fx = queued_damage_fx::admit_observed_source(&mut world, &damage_fx_source, rows);
    for (id, team) in [(0, Team::USA), (1, Team::China)] {
        let mut player = Player::new(id, team, label, id == 0);
        player.alliance_team = id as i32;
        player.is_alive = true;
        world.add_player(player);
    }
    (world, fx)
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

    pub fn take_fx(&self) -> Vec<Observation> {
        self.fx.try_iter().collect()
    }

    pub fn expect_fx(&self, level: &str, source: Option<ObjectId>) {
        let observed = self.take_fx();
        assert_eq!(
            observed
                .iter()
                .map(|event| (event.list.clone(), event.victim, event.source))
                .collect::<Vec<_>>(),
            vec![(
                format!("FX_{}_{level}", self.rows),
                Some(self.victim.0),
                source.map(|id| id.0)
            )]
        );
        // The actual native list ran before this report. These are the Sound
        // names from its compiled nuggets, not a Common dispatch log or a
        // claim that an audio device played the sound.
        assert_eq!(
            observed
                .into_iter()
                .flat_map(|event| event.sounds)
                .collect::<Vec<_>>(),
            vec![format!("Sound_{}_{level}", self.rows)]
        );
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
