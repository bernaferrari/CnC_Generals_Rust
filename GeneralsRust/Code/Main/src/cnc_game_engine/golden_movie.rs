//! Films a staged match picture by picture, for clips to share.
//!
//! `GENERALS_GOLDEN_MOVIE=<dir>@<first frame>` on top of a golden capture
//! writes sixty pictures for every second of the match, from that logic frame
//! up to the freeze. The match waits for its pictures, so a busy machine makes
//! filming slower and never the film.
//! `GENERALS_GOLDEN_PATH=<x>,<z>,<zoom>,<yaw>,<pitch>@<frame>[;...]` moves the
//! camera from place to place, turned by degrees off the usual direction.
//! The interface stays out of the picture.
use std::path::PathBuf;
use std::time::{Duration, Instant};

const HALF: Duration = Duration::from_nanos(16_666_667);
const TICK: Duration = Duration::from_nanos(33_333_334);
/// Pictures on their way to the disk before the match has to wait.
const PENDING: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Shot { at: [f32; 5], frame: u32 }

fn parse_path(text: &str) -> Option<Vec<Shot>> {
    text.split(';').map(|entry| {
        let (place, frame) = entry.trim().split_once('@')?;
        let at: Vec<f32> = place.split(',').map(|n| n.trim().parse().ok()).collect::<Option<_>>()?;
        Some(Shot { at: at.try_into().ok()?, frame: frame.parse().ok()? })
    }).collect()
}

/// Where the camera is at that moment, slow at both ends of every move.
fn place(path: &[Shot], frame: f32) -> Option<[f32; 5]> {
    let next = path.iter().position(|s| s.frame as f32 > frame);
    let (a, b) = match next {
        Some(0) => return Some(path[0].at),
        Some(i) => (path[i - 1], path[i]),
        None => return path.last().map(|s| s.at),
    };
    let t = (frame - a.frame as f32) / (b.frame - a.frame) as f32;
    let t = t * t * (3. - 2. * t);
    Some(std::array::from_fn(|i| a.at[i] + (b.at[i] - a.at[i]) * t))
}

#[derive(Debug, Clone)]
pub(crate) struct GoldenMovie {
    dir: PathBuf,
    first: u32,
    path: Vec<Shot>,
    /// The usual direction of the camera, once it has been looked up.
    usual: Option<[f32; 2]>,
    /// The next picture is the one between two steps of the match.
    between: bool,
    last: Option<u64>,
    pending: Vec<PathBuf>,
}

impl GoldenMovie {
    pub(super) fn from_env() -> Option<Self> {
        let text = std::env::var("GENERALS_GOLDEN_MOVIE").ok()?;
        let (dir, first) = text.rsplit_once('@')?;
        Some(Self {
            dir: dir.into(), first: first.parse().ok()?,
            path: std::env::var("GENERALS_GOLDEN_PATH").ok().and_then(|text| parse_path(&text)).unwrap_or_default(),
            usual: None, between: false, last: None, pending: Vec::new(),
        })
    }

    pub(super) fn rolling(&self) -> bool { self.last.is_some() }

    pub(super) fn alpha(&self) -> f32 { if self.between { 1. } else { 0.5 } }
}

impl super::CnCGameEngine {
    fn golden_movie(&mut self) -> Option<(&mut GoldenMovie, u32)> {
        let frame = self.golden_source_frame()?;
        let golden = self.host.golden_capture.as_mut().filter(|g| !g.logic_frozen())?;
        let movie = golden.movie.as_mut().filter(|m| frame >= m.first)?;
        Some((movie, frame))
    }

    pub(super) fn golden_movie_rolls(&mut self) -> bool { self.golden_movie().is_some() }

    /// Whether the match goes on before the next picture, if a film is made.
    pub(super) fn golden_movie_step(&mut self) -> Option<bool> {
        let (movie, frame) = self.golden_movie()?;
        let step = movie.last.is_none() || movie.between;
        movie.between = !step;
        self.render.ww3d.lock().set_fixed_clock(Some(ww3d_engine::FixedClock { total_time: TICK * frame, delta_time: TICK }));
        Some(step)
    }

    /// Places the camera and asks for the picture about to be drawn.
    pub(super) fn golden_movie_before_draw(&mut self) {
        let Some((movie, frame)) = self.golden_movie() else { return };
        let between = movie.between;
        let number = u64::from(frame) * 2 + u64::from(between);
        if movie.last.is_some_and(|last| last >= number) { return; }
        movie.last = Some(number);
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            movie.pending.retain(|p| !p.is_file());
            if movie.pending.len() < PENDING || Instant::now() > deadline { break; }
            std::thread::sleep(Duration::from_millis(2));
        }
        let picture = movie.dir.join(format!("{number:07}.png"));
        movie.pending.push(picture.clone());
        let to = place(&movie.path, frame as f32 + if between { 0.5 } else { 0. });
        let usual = movie.usual;
        // Gives the picture the room of the control bar, which comes back by itself.
        if self.tactical_viewport_size().1 < self.application.window.inner_size().height as f32 { self.hide_control_bar(); }
        if let Some([x, z, zoom, turn, tilt]) = to {
            let camera = &mut self.game_logic.view.session_view.camera;
            let usual = usual.unwrap_or([camera.camera_yaw_radians, camera.camera_pitch_radians]);
            camera.camera_yaw_radians = usual[0] + turn.to_radians();
            camera.camera_pitch_radians = usual[1] + tilt.to_radians();
            camera.invalidate_constraints();
            camera.camera_zoom = zoom.clamp(0.15, 4.);
            self.host_player_look_at(glam::Vec3::new(x, 0., z));
            self.apply_camera_orbit_transform();
            if let Some((movie, _)) = self.golden_movie() { movie.usual = Some(usual); }
        }
        let mut ww3d = self.render.ww3d.lock();
        ww3d.set_fixed_clock(Some(ww3d_engine::FixedClock {
            total_time: TICK * frame + if between { HALF } else { Duration::ZERO }, delta_time: HALF,
        }));
        ww3d.make_screenshot(&picture);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_camera_glides_between_its_places_and_rests_at_the_ends() {
        let path = parse_path("0,0,1,0,0@10; 100,50,0.5,20,4@20").unwrap();
        assert_eq!(place(&path, 5.), Some([0., 0., 1., 0., 0.]));
        assert_eq!(place(&path, 15.), Some([50., 25., 0.75, 10., 2.]));
        assert!(place(&path, 11.).unwrap()[0] < 5.);
        assert_eq!(place(&path, 99.), Some([100., 50., 0.5, 20., 4.]));
        assert_eq!(parse_path("1,2,3@4"), None);
    }
}
