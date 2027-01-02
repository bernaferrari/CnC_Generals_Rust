//! Campaign and Challenge loading: the briefing, its movie and its audio.

use std::time::UNIX_EPOCH;

use super::{LoadScreen, LoadScreenKind};
use crate::game_text::GameText;
use crate::gui::campaign_manager::CampaignManager;
use crate::gui::challenge_generals::{ChallengeGenerals, GeneralPersona};
use crate::gui::load_movies::{LoadMovieAction, LoadMovieLayer, LoadMovieStep};
use crate::gui::menu_audio::MenuAudioHandle;

const FRAME_TELETYPE_START: i32 = 24;
const FRAME_PORTRAITS_START: i32 = 35;
const FRAME_VS_ANIM_START: i32 = 98;
const FRAME_RIGHT_VOICE: i32 = 140;
const TELETYPE_UPDATE_FREQ: i32 = 2;

/// What the loading screen shows behind its progress bar.
#[derive(Default)]
pub struct MissionDeployment {
    pub background: Option<String>,
    pub lines: Vec<String>,
    pub commanders: [MissionCommander; 2],
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MissionCommander {
    pub portrait: Option<String>,
    pub name: String,
    pub rank: String,
    pub strategy: String,
}

/// The movie layers and the Challenge captions typed so far.
pub struct MissionMovieFrame {
    pub layers: [Option<(u32, u32, Vec<u8>)>; 4],
    pub labels: [[String; 4]; 2],
}

/// Result of one prelude step. The event loop runs between steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreludeStep {
    Pending { frame_changed: bool },
    Finished,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Prelude {
    #[default]
    NotRequired,
    Movie,
    Done,
    /// The movie could not be opened. C++ returns before any loading audio.
    Failed,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Commander {
    pub(super) shown: MissionCommander,
    pub(super) movie: String,
    pub(super) name_sound: String,
    pub(super) taunts: [String; 3],
}

#[derive(Default)]
pub(super) struct MissionLoad {
    pub(super) prelude: Prelude,
    /// Player and opponent of a Challenge.
    pub(super) commanders: Option<[Commander; 2]>,
    pub(super) frame: i32,
    pub(super) challenge_audio_played: bool,
    pub(super) ambient: Option<MenuAudioHandle>,
}

impl LoadScreen<'_> {
    /// Open the mission's movie and describe its briefing.
    pub fn begin_mission(&mut self, kind: LoadScreenKind) -> MissionDeployment {
        self.end_mission();
        let (deployment, commanders) = match kind {
            LoadScreenKind::SinglePlayer => (campaign_deployment(self.campaign), None),
            LoadScreenKind::Challenge => {
                let Some(commanders) = challenge_commanders(self.campaign, self.generals) else {
                    return MissionDeployment::default();
                };
                let deployment = MissionDeployment {
                    commanders: commanders.each_ref().map(|commander| commander.shown.clone()),
                    ..Default::default()
                };
                (deployment, Some(commanders))
            }
            LoadScreenKind::ShellGame | LoadScreenKind::Multiplayer => {
                unreachable!("{kind:?} has no mission briefing")
            }
        };
        let movie = self
            .campaign
            .get_current_mission()
            .map(|mission| mission.movie_label.trim())
            .unwrap_or_default();
        // A campaign mission without a movie has no prelude at all, but a
        // Challenge without one counts as a movie that would not open.
        self.state.mission.prelude = if movie.is_empty() && commanders.is_none() {
            Prelude::NotRequired
        } else if self.state.movies.play(LoadMovieLayer::Background, movie) {
            Prelude::Movie
        } else {
            Prelude::Failed
        };
        self.state.mission.commanders = commanders;
        deployment
    }

    pub fn end_mission(&mut self) {
        let mission = std::mem::take(&mut self.state.mission);
        if let Some(ambient) = mission.ambient {
            let _ = self.audio.stop(ambient);
        }
        self.state.movies.reset();
    }

    /// Advance the movie by at most one frame. An unfocused campaign movie is
    /// skipped; an unfocused Challenge movie plays on without being shown.
    pub fn advance_prelude(&mut self, focused: bool) -> PreludeStep {
        if self.state.mission.prelude != Prelude::Movie {
            return PreludeStep::Finished;
        }
        let challenge = self.state.mission.commanders.is_some();
        let action = if focused {
            LoadMovieAction::Present
        } else if challenge {
            LoadMovieAction::AdvanceHidden
        } else {
            LoadMovieAction::Skip
        };
        let completed = match self.state.movies.advance_background(action) {
            LoadMovieStep::Waiting => return PreludeStep::Pending { frame_changed: false },
            LoadMovieStep::Skipped => false,
            LoadMovieStep::Complete => true,
            LoadMovieStep::Advanced { frame_index, completed, presented } => {
                if challenge && presented {
                    self.show_challenge_frames(frame_index);
                }
                if !completed {
                    return PreludeStep::Pending { frame_changed: presented };
                }
                true
            }
        };
        self.state.movies.finish_background(!challenge, completed);
        game_engine::common::system::set_fp_mode();
        self.state.mission.prelude = Prelude::Done;
        if challenge {
            self.play_challenge_audio();
        } else {
            self.state.mission.ambient = self.play("LoadScreenAmbient");
        }
        PreludeStep::Finished
    }

    /// The map is loaded. A Challenge whose movie never ran still gets its
    /// opponent's taunt.
    pub fn finish_loading(&mut self) {
        self.play_challenge_audio();
    }

    /// The picture after a prelude step, or `None` once the movie is over.
    pub fn movie_frame(&mut self) -> Option<MissionMovieFrame> {
        if self.state.mission.prelude != Prelude::Movie {
            return None;
        }
        let movies = &mut self.state.movies;
        let layers = LoadMovieLayer::ALL.map(|layer| movies.frame(layer));
        layers[0].as_ref()?;
        let typed = ((self.state.mission.frame - FRAME_TELETYPE_START).max(0) / TELETYPE_UPDATE_FREQ) as usize;
        let labels = self.state.mission.commanders.as_ref().map_or_else(Default::default, |both| {
            both.each_ref().map(|Commander { shown, .. }| {
                [&shown.name, &shown.name, &shown.rank, &shown.strategy]
                    .map(|text| text.chars().take(typed).collect())
            })
        });
        Some(MissionMovieFrame { layers, labels })
    }

    /// Start everything authored up to `frame`, then step the movies it started.
    pub(super) fn show_challenge_frames(&mut self, frame: i32) {
        let Some([player, opponent]) = self.state.mission.commanders.clone() else {
            return;
        };
        for frame in self.state.mission.frame + 1..=frame {
            match frame {
                FRAME_PORTRAITS_START => {
                    self.state.movies.play(LoadMovieLayer::Left, &player.movie);
                    self.state.movies.play(LoadMovieLayer::Right, &opponent.movie);
                    self.play(&player.name_sound);
                }
                FRAME_VS_ANIM_START => {
                    self.state.movies.play(LoadMovieLayer::Versus, "VSSmall");
                    self.play("Taunts_GCAnnouncer12");
                }
                FRAME_RIGHT_VOICE => {
                    self.play(&opponent.name_sound);
                }
                _ => {}
            }
        }
        self.state.movies.update();
        self.state.mission.frame = self.state.mission.frame.max(frame);
        self.audio.pump();
    }

    fn play_challenge_audio(&mut self) {
        let mission = &mut self.state.mission;
        let Some([_, opponent]) = &mission.commanders else {
            return;
        };
        if mission.challenge_audio_played || mission.prelude == Prelude::Failed {
            return;
        }
        mission.challenge_audio_played = true;
        let seed = game_engine::common::clock::wall_time()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.subsec_nanos() as usize);
        let taunt = opponent.taunts[seed % opponent.taunts.len()].clone();
        self.play(&taunt);
        self.state.mission.ambient = self.play("LoadScreenAmbient");
    }

    fn play(&mut self, event: &str) -> Option<MenuAudioHandle> {
        (!event.is_empty()).then(|| self.audio.play(event)).flatten()
    }
}

fn campaign_deployment(campaigns: &CampaignManager) -> MissionDeployment {
    let background = campaigns
        .get_current_campaign()
        .and_then(|campaign| campaign_background(&campaign.name));
    let mut lines = Vec::new();
    if let Some(mission) = campaigns.get_current_mission() {
        lines = std::iter::once(&mission.location_name_label)
            .chain(&mission.mission_objectives_label)
            .chain(&mission.unit_names)
            .filter(|label| !label.is_empty())
            .map(|label| GameText::fetch(label))
            .filter(|line| !line.trim().is_empty())
            .collect();
    }
    MissionDeployment {
        background: background.map(str::to_owned),
        lines,
        ..Default::default()
    }
}

pub(super) fn campaign_background(campaign_name: &str) -> Option<&'static str> {
    [
        ("USA", "MissionLoad_USA"),
        ("GLA", "MissionLoad_GLA"),
        ("China", "MissionLoad_China"),
    ]
    .into_iter()
    .find_map(|(name, image)| campaign_name.eq_ignore_ascii_case(name).then_some(image))
}

fn challenge_commanders(
    campaigns: &CampaignManager,
    generals: &ChallengeGenerals,
) -> Option<[Commander; 2]> {
    let campaign = campaigns.get_current_campaign()?;
    let mission = campaigns.get_current_mission()?;
    let player = generals.player_general_by_campaign_name(&campaign.name)?;
    let opponent = generals.general_by_general_name(&mission.general_name)?;
    Some([
        commander(player, player.portrait_movie_left_name()),
        commander(opponent, opponent.portrait_movie_right_name()),
    ])
}

fn commander(persona: &GeneralPersona, movie: &str) -> Commander {
    Commander {
        shown: MissionCommander {
            portrait: persona.bio_portrait_large().map(str::to_owned),
            name: GameText::fetch(persona.bio_name()),
            rank: GameText::fetch(persona.bio_rank()),
            strategy: GameText::fetch(persona.bio_strategy()),
        },
        movie: movie.to_owned(),
        name_sound: persona.name_sound().to_owned(),
        taunts: [
            persona.taunt_sound_1().to_owned(),
            persona.taunt_sound_2().to_owned(),
            persona.taunt_sound_3().to_owned(),
        ],
    }
}
