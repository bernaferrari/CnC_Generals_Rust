//! One allocation per admitted world. A tick takes that allocation, including
//! its service identity. While it is away the host can read only presentation
//! facts captured before dispatch. Neither state can represent two worlds.
use crate::game_logic::GameLogic;
#[cfg(feature = "game_client")]
use std::sync::{Arc, Weak};

#[cfg(feature = "game_client")]
pub(super) struct DisplayedMatch {
    epoch: u64,
    owner: Weak<gamelogic::system::engine_stores::WorldServices>,
    pub(super) view: super::native_frame_receiver::DrawView,
    #[cfg(gpui_menu_native)]
    grab_origin: Option<GrabOrigin>,
    pub(super) power: Option<game_client::gui::window_draw_context::ReceivingPowerObservation>,
    pub(super) status: Option<super::dispatch::RuntimeWorldStatus>,
    pub(super) input_enabled: bool,
    pub(super) visual_speed: f32,
}

#[cfg(gpui_menu_native)]
pub(super) struct TerrainGrab {
    pub(super) from: (f32, f32),
    pub(super) to: (f32, f32),
    pub(super) plane: f32,
}

// Only these three fields change when projecting a drag on the displayed view.
// Rebase every coalesced event on the same camera, including after a map edge.
#[cfg(gpui_menu_native)]
struct GrabOrigin {
    target: glam::Vec3,
    eye: glam::Vec3,
    view: glam::Mat4,
}

#[cfg(gpui_menu_native)]
impl DisplayedMatch {
    fn restore_grab_origin(&mut self) {
        if let Some(base) = self.grab_origin.take() {
            self.view.target = base.target;
            self.view.camera.camera_position = base.eye;
            self.view.camera.view_matrix = base.view;
        }
    }
}

pub(crate) struct MatchOwner {
    state: State,
}

enum State {
    Host(Box<GameLogic>),
    #[cfg(feature = "game_client")]
    Simulating(DisplayedMatch),
}

impl MatchOwner {
    pub(super) fn new(world: GameLogic) -> Self {
        Self {
            state: State::Host(Box::new(world)),
        }
    }

    pub(super) fn try_host(&self) -> Option<&GameLogic> {
        match &self.state {
            State::Host(world) => Some(world),
            #[cfg(feature = "game_client")]
            State::Simulating(_) => None,
        }
    }

    pub(super) fn is_simulating(&self) -> bool {
        self.try_host().is_none()
    }

    #[cfg(feature = "game_client")]
    pub(super) fn can_dispatch_retained_draws(&self) -> bool {
        // W3DView.cpp:1515–1590 finishes the filter before drawing the
        // camera-locked object. A worker copy cannot commit a LookAt or fade.
        self.try_host().is_some_and(|world| !world.view.session_view.filter.requires_live_draw())
    }

    #[cfg(feature = "game_client")]
    pub(super) fn displayed(&self) -> Option<&DisplayedMatch> {
        match &self.state {
            State::Simulating(frame) => Some(frame),
            State::Host(_) => None,
        }
    }

    #[cfg(gpui_menu_native)]
    pub(super) fn preview_terrain_grab(
        &mut self,
        gesture: Option<TerrainGrab>,
    ) -> Option<glam::Vec3> {
        let State::Simulating(display) = &mut self.state else { return None };
        display.restore_grab_origin();
        let TerrainGrab { from, to, plane } = gesture?;
        let base = GrabOrigin {
            eye: display.view.camera.camera_position,
            view: display.view.camera.view_matrix,
            target: display.view.target,
        };
        if !display.view.preview_grab(from, to, plane) {
            return None;
        }
        display.grab_origin = Some(base);
        Some(display.view.camera.camera_position)
    }

    #[cfg(feature = "game_client")]
    pub(super) fn displayed_camera_mut(
        &mut self,
    ) -> &mut crate::presentation_frame::camera::SessionCamera {
        match &mut self.state {
            State::Host(world) => &mut world.view.session_view.camera,
            State::Simulating(display) => {
                #[cfg(gpui_menu_native)]
                display.restore_grab_origin();
                &mut display.view.camera
            }
        }
    }

    #[track_caller]
    pub(super) fn host(&self) -> &GameLogic {
        self.try_host()
            .expect("live match read during a worker tick")
    }

    #[track_caller]
    pub(super) fn host_mut(&mut self) -> &mut GameLogic {
        match &mut self.state {
            State::Host(world) => world,
            #[cfg(feature = "game_client")]
            State::Simulating(_) => panic!("live match mutation during a worker tick"),
        }
    }

    pub(super) fn replace(&mut self, next: GameLogic) -> GameLogic {
        std::mem::replace(self.host_mut(), next)
    }

    #[cfg(feature = "game_client")]
    pub(super) fn start_tick(
        &mut self,
        epoch: u64,
        power: Option<game_client::gui::window_draw_context::ReceivingPowerObservation>,
        status: Option<super::dispatch::RuntimeWorldStatus>,
    ) -> Box<GameLogic> {
        let world = self.host();
        let display = DisplayedMatch {
            epoch,
            owner: Arc::downgrade(&world.services.world_services),
            view: super::native_frame_receiver::DrawView::from_session_view(
                &world.view.session_view,
            ),
            #[cfg(gpui_menu_native)]
            grab_origin: None,
            power,
            status,
            input_enabled: world.script_input_enabled(),
            visual_speed: world.visual_speed_multiplier(),
        };
        match std::mem::replace(&mut self.state, State::Simulating(display)) {
            State::Host(world) => world,
            State::Simulating(_) => unreachable!("host borrow checked above"),
        }
    }

    #[cfg(feature = "game_client")]
    pub(super) fn finish_tick(&mut self, epoch: u64, world: Box<GameLogic>) -> Result<(), String> {
        let Some(display) = self.displayed() else {
            return Err("unsolicited simulation result".into());
        };
        if epoch != display.epoch || !display.owner.ptr_eq(&Arc::downgrade(&world.services.world_services)) {
            return Err("simulation result belongs to another match".into());
        }
        self.state = State::Host(world);
        Ok(())
    }
}

// Synchronous gameplay adapters operate only while the host has control.
// Display and input routing must use displayed() or try_host() instead.
impl std::ops::Deref for MatchOwner {
    type Target = GameLogic;
    #[track_caller]
    fn deref(&self) -> &GameLogic {
        self.host()
    }
}
impl std::ops::DerefMut for MatchOwner {
    #[track_caller]
    fn deref_mut(&mut self) -> &mut GameLogic {
        self.host_mut()
    }
}

#[cfg(all(test, feature = "game_client"))]
mod tests {
    use super::*;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;

    fn fixture(seed: u32) -> MatchOwner {
        let mut world = GameLogic::new();
        world.set_logic_random_seed(seed);
        let mut template = ThingTemplate::new("Scout");
        template.set_health(100.);
        template.add_kind_of(KindOf::Infantry);
        let mut unit = Object::new(template, ObjectId(13), Team::USA);
        let position = Vec3::new(seed as f32, 0., 12.);
        unit.set_position(position);
        world.add_object(unit);
        world.view.session_view.camera.camera_position = position;
        MatchOwner::new(world)
    }

    #[test]
    fn stateful_filters_keep_the_draw_owner_until_the_last_admitted_step() {
        use super::super::native_frame_receiver::DrawView;
        use game_client::display::view::{FilterMode, FilterType, Point3, Vector2};

        let mut owner = fixture(23);
        let peer = fixture(42);
        assert!(owner.can_dispatch_retained_draws());
        let mut world = owner.start_tick(1, None, None);
        assert!(!owner.can_dispatch_retained_draws());
        // A script may start a fade during the outstanding tick. Admission
        // must consult the returned owner, even if its preceding view was clear.
        let filter = &mut world.view.session_view.filter;
        filter.set_mode(FilterMode::BWBlackAndWhite);
        filter.set_filter(FilterType::BlackAndWhite);
        filter.set_fade_parameters(3, -1);
        owner.finish_tick(1, world).unwrap();
        for step in 1..=3 {
            assert!(!owner.can_dispatch_retained_draws());
            assert!(peer.can_dispatch_retained_draws());
            let session = &mut owner.host_mut().view.session_view;
            let mut draw = DrawView::take(session);
            draw.filter.tick_fade();
            let post = draw.filter.post_render(1, Vector2::zero());
            assert!((post.fade - (1. - step as f32 / 3.)).abs() < 1e-6);
            draw.finish(session);
        }
        assert_eq!(owner.view.session_view.filter.filter(), FilterType::Null);
        assert!(owner.can_dispatch_retained_draws());

        let filter = &mut owner.host_mut().view.session_view.filter;
        filter.set_mode(FilterMode::CrossfadeFbMask);
        filter.set_filter(FilterType::Crossfade);
        filter.set_fade_parameters(1, 1);
        assert!(!owner.can_dispatch_retained_draws());
        owner.view.session_view.filter.tick_fade();
        assert!(owner.can_dispatch_retained_draws(), "static filter can be redrawn");

        let target = Point3::new(10., 20., 30.);
        let filter = &mut owner.host_mut().view.session_view.filter;
        filter.set_mode(FilterMode::MBInAndOutAlpha);
        filter.set_filter(FilterType::MotionBlur);
        filter.set_pos(target);
        let mut look_at = Vec::new();
        for tick in 1..=24 {
            assert!(!owner.can_dispatch_retained_draws());
            let session = &mut owner.host_mut().view.session_view;
            let mut draw = DrawView::take(session);
            let post = draw.filter.post_render(tick, Vector2::zero());
            if let Some(point) = post.look_at {
                look_at.push((tick, point));
            }
            draw.finish(session);
        }
        assert_eq!(look_at, [(12, target)]);
        assert!(owner.can_dispatch_retained_draws());
        assert!(peer.can_dispatch_retained_draws());
    }

    #[cfg(gpui_menu_native)]
    #[test]
    fn repeated_grabs_are_absolute_and_expire_at_handoff_or_resize() {
        let mut owner = fixture(23);
        let bounds = (Vec3::ZERO, Vec3::new(2000., 0., 2000.));
        let view = &mut owner.host_mut().view.session_view;
        view.target = Vec3::new(1000., 0., 1000.);
        view.camera.constraints.recalculate(bounds.0, bounds.1, 30.).unwrap();
        view.set_camera_transform(bounds, &mut |_| unreachable!()).unwrap();
        let original = view.camera.camera_position;
        let mut world = owner.start_tick(3, None, None);
        let drag = |x| Some(TerrainGrab { from: (320., 240.), to: (x, 240.), plane: 0. });
        let first = owner.preview_terrain_grab(drag(360.)).unwrap();
        assert_ne!(first, original);
        assert_eq!(owner.preview_terrain_grab(drag(360.)), Some(first));
        assert_ne!(owner.preview_terrain_grab(drag(300.)).unwrap(), first);
        assert_eq!(owner.preview_terrain_grab(drag(320.)), None);
        assert_eq!(owner.displayed().unwrap().view.camera.camera_position, original);
        assert_eq!(owner.preview_terrain_grab(drag(360.)), Some(first));
        assert_eq!(owner.displayed_camera_mut().camera_position, original);
        assert_eq!(owner.preview_terrain_grab(drag(360.)), Some(first));
        assert_eq!(world.view.session_view.camera.camera_position, original);
        world.view.session_view.camera.camera_position = Vec3::X;
        owner.finish_tick(3, world).unwrap();
        assert_eq!(owner.host().view.session_view.camera.camera_position, Vec3::X);
        assert_eq!(owner.preview_terrain_grab(drag(360.)), None);
    }

    #[test]
    fn interleaved_matches_keep_their_allocation_camera_objects_and_rng() {
        let (mut first, mut peer) = (fixture(7), fixture(23));
        let addresses = [
            std::ptr::from_ref(first.host()),
            std::ptr::from_ref(peer.host()),
        ];
        let seeds = [
            first.host().timing.logic_random.seed_words(),
            peer.host().timing.logic_random.seed_words(),
        ];
        assert_ne!(seeds[0], seeds[1]);
        let mut a = first.start_tick(1, None, None);
        let b = peer.start_tick(1, None, None);
        assert!(first.try_host().is_none() && peer.try_host().is_none());
        a.view.session_view.camera.camera_position = Vec3::Y;
        assert_eq!(first.displayed().unwrap().view.camera.camera_position.x, 7.);
        first.displayed_camera_mut().camera_position = Vec3::Z;
        assert_eq!(peer.displayed().unwrap().view.camera.camera_position.x, 23.);
        peer.finish_tick(1, b).unwrap();
        assert!(first.is_simulating());
        first.finish_tick(1, a).unwrap();
        assert_eq!(first.host().view.session_view.camera.camera_position, Vec3::Y);
        for (i, owner) in [&first, &peer].into_iter().enumerate() {
            assert_eq!(std::ptr::from_ref(owner.host()), addresses[i]);
            assert_eq!(owner.host().timing.logic_random.seed_words(), seeds[i]);
            assert_eq!(
                owner
                    .host()
                    .host_object(ObjectId(13))
                    .unwrap()
                    .get_position()
                    .x,
                [7., 23.][i]
            );
            assert!(owner.displayed().is_none());
        }
    }

    #[test]
    fn same_epoch_cannot_admit_another_instances_result() {
        let mut owner = fixture(7);
        let mut peer = fixture(7);
        let actual = owner.start_tick(42, None, None);
        let wrong = peer.start_tick(42, None, None);
        assert!(owner.finish_tick(42, wrong).is_err());
        assert!(owner.is_simulating());
        owner.finish_tick(42, actual).unwrap();
        let stale = owner.start_tick(43, None, None);
        assert!(owner.finish_tick(42, stale).is_err());
        assert!(owner.try_host().is_none());
    }
}
