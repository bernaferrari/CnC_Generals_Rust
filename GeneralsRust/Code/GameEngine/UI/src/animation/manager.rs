use super::*;

/// Animation window manager for handling screen transitions (C++-accurate).
pub struct AnimateWindowManager<T: AnimationTarget> {
    win_list: Vec<AnimateWindow<T>>,
    win_must_finish_list: Vec<AnimateWindow<T>>,
    needs_update: bool,
    reverse: bool,
    screen_size: (i32, i32),
    policies: AnimationPolicies,
}

// Keep the policies separate from the lists they operate on so registration,
// forward updates and reversal all use the same style dispatch.
struct AnimationPolicies {
    slide_from_right: ProcessAnimateWindowSlideFromRight,
    slide_from_right_fast: ProcessAnimateWindowSlideFromRight,
    slide_from_left: ProcessAnimateWindowSlideFromLeft,
    slide_from_top: ProcessAnimateWindowSlideFromTop,
    slide_from_top_fast: ProcessAnimateWindowSlideFromTop,
    slide_from_bottom: ProcessAnimateWindowSlideFromBottom,
    slide_from_bottom_timed: ProcessAnimateWindowSlideFromBottomTimed,
    spiral: ProcessAnimateWindowSpiral,
    no_op: ProcessAnimateWindowNoOp,
}

impl AnimationPolicies {
    fn new(screen_size: (i32, i32)) -> Self {
        Self {
            slide_from_right: ProcessAnimateWindowSlideFromRight::new(),
            slide_from_right_fast: ProcessAnimateWindowSlideFromRight::fast(),
            slide_from_left: ProcessAnimateWindowSlideFromLeft::new(),
            slide_from_top: ProcessAnimateWindowSlideFromTop::new(),
            slide_from_top_fast: ProcessAnimateWindowSlideFromTop::fast(),
            slide_from_bottom: ProcessAnimateWindowSlideFromBottom::new(),
            slide_from_bottom_timed: ProcessAnimateWindowSlideFromBottomTimed::new(),
            spiral: ProcessAnimateWindowSpiral::new(screen_size),
            no_op: ProcessAnimateWindowNoOp,
        }
    }

    fn get<T: AnimationTarget>(
        &mut self,
        anim_type: AnimationType,
    ) -> &mut dyn ProcessAnimateWindow<T> {
        match anim_type {
            AnimationType::SlideRight => &mut self.slide_from_right,
            AnimationType::SlideRightFast => &mut self.slide_from_right_fast,
            AnimationType::SlideLeft => &mut self.slide_from_left,
            AnimationType::SlideTop => &mut self.slide_from_top,
            AnimationType::SlideTopFast => &mut self.slide_from_top_fast,
            AnimationType::SlideBottom => &mut self.slide_from_bottom,
            AnimationType::SlideBottomTimed => &mut self.slide_from_bottom_timed,
            AnimationType::Spiral => &mut self.spiral,
            AnimationType::None => &mut self.no_op,
        }
    }
}

impl<T: AnimationTarget> AnimateWindowManager<T> {
    pub fn new() -> Self {
        let screen_size = (800, 600);
        Self {
            win_list: Vec::new(),
            win_must_finish_list: Vec::new(),
            needs_update: false,
            reverse: false,
            screen_size,
            policies: AnimationPolicies::new(screen_size),
        }
    }

    pub fn set_screen_size(&mut self, width: i32, height: i32) {
        self.screen_size = (width, height);
        self.policies.spiral = ProcessAnimateWindowSpiral::new(self.screen_size);
    }

    pub fn init(&mut self) {
        self.win_list.clear();
        self.win_must_finish_list.clear();
        self.needs_update = false;
        self.reverse = false;
    }

    pub fn reset(&mut self) {
        self.reset_to_rest_position();
        self.win_list.clear();
        self.win_must_finish_list.clear();
        self.needs_update = false;
        self.reverse = false;
    }

    pub fn update(&mut self) {
        self.update_at(Instant::now());
    }

    /// Advance one original shell update at the caller's timestamp.
    /// Velocity styles advance once per call, rather than by elapsed time.
    pub fn update_at(&mut self, now: Instant) {
        let reverse = self.reverse;
        let screen_size = self.screen_size;
        let mut advance = |anim_win: &mut AnimateWindow<T>| {
            let process = self.policies.get::<T>(anim_win.anim_type);
            if reverse {
                process.reverse_animate_window(anim_win, now, screen_size)
            } else {
                process.update_animate_window(anim_win, now, screen_size)
            }
        };

        if self.needs_update {
            self.needs_update = false;
            for anim_win in &mut self.win_must_finish_list {
                // Every window advances, even if an earlier one is unfinished.
                self.needs_update |= !advance(anim_win);
            }
        }

        for anim_win in &mut self.win_list {
            advance(anim_win);
        }
    }

    pub fn register_window(
        &mut self,
        window: T,
        anim_type: AnimationType,
        needs_to_finish: bool,
        duration_ms: u64,
        delay_ms: u64,
    ) {
        if anim_type == AnimationType::None {
            // None never enters either animation list.
            return;
        }
        let mut anim_win = AnimateWindow::new(window, anim_type, needs_to_finish);
        anim_win.set_delay(delay_ms);
        let screen_size = self.screen_size;
        let process = self.policies.get::<T>(anim_type);
        process.set_max_duration(duration_ms);
        process.init_animate_window(&mut anim_win, screen_size);
        if needs_to_finish {
            self.win_must_finish_list.push(anim_win);
            self.needs_update = true;
        } else {
            self.win_list.push(anim_win);
        }
    }

    pub fn reverse_animate_window(&mut self) {
        self.reverse = true;
        self.needs_update = true;
        let screen_size = self.screen_size;
        let max_delay = self
            .win_must_finish_list
            .iter()
            .map(AnimateWindow::get_delay)
            .max()
            .unwrap_or(0);
        for (windows, delay) in [
            (&mut self.win_must_finish_list, max_delay),
            (&mut self.win_list, 0),
        ] {
            for anim_win in windows {
                self.policies
                    .get::<T>(anim_win.anim_type)
                    .init_reverse_animate_window(anim_win, delay, screen_size);
                anim_win.finished = false;
            }
        }
    }

    pub fn reset_to_rest_position(&mut self) {
        for anim_win in self
            .win_must_finish_list
            .iter_mut()
            .chain(&mut self.win_list)
        {
            let rest_pos = anim_win.rest_pos;
            anim_win.window.set_position(rest_pos.x, rest_pos.y);
        }
    }

    pub fn is_finished(&self) -> bool {
        !self.needs_update
    }

    pub fn is_reversed(&self) -> bool {
        self.reverse
    }

    pub fn is_empty(&self) -> bool {
        self.win_list.is_empty() && self.win_must_finish_list.is_empty()
    }
}

impl<T: AnimationTarget> Default for AnimateWindowManager<T> {
    fn default() -> Self {
        Self::new()
    }
}
