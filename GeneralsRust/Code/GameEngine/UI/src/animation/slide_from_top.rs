use super::*;

pub(super) struct ProcessAnimateWindowSlideFromTop {
    max_vel: Coord2DF,
    slow_down_threshold: i32,
    slow_down_ratio: f32,
    speed_up_ratio: f32,
}

impl ProcessAnimateWindowSlideFromTop {
    pub(super) fn new() -> Self {
        let slow_down_ratio = 0.67;
        Self {
            max_vel: Coord2DF::new(0.0, 40.0),
            slow_down_threshold: 80,
            slow_down_ratio,
            speed_up_ratio: 2.0 - slow_down_ratio,
        }
    }

    pub(super) fn fast() -> Self {
        let slow_down_ratio = 0.67;
        Self {
            max_vel: Coord2DF::new(0.0, 60.0),
            slow_down_threshold: 40,
            slow_down_ratio,
            speed_up_ratio: 4.0 - slow_down_ratio,
        }
    }
}

impl<T: AnimationTarget> ProcessAnimateWindow<T> for ProcessAnimateWindowSlideFromTop {
    fn init_reverse_animate_window(
        &self,
        anim_win: &mut AnimateWindow<T>,
        max_delay_ms: u64,
        _screen_size: (i32, i32),
    ) {
        anim_win.reverse_slide(max_delay_ms);
    }

    fn init_animate_window(&self, anim_win: &mut AnimateWindow<T>, screen_size: (i32, i32)) {
        let (screen_width, _) = screen_size;
        let rest_pos = {
            let win = &anim_win.window;
            let (x, y) = win.get_position();
            Coord2D::new(x, y)
        };
        let end_pos = rest_pos;
        let travel_distance = screen_width;
        let start_pos = Coord2D::new(rest_pos.x, rest_pos.y - travel_distance);
        let cur_pos = start_pos;
        {
            let win = &mut anim_win.window;
            let _ = win.set_position(start_pos.x, start_pos.y);
        }
        let vel = self.max_vel;
        anim_win.set_anim_data(
            start_pos,
            end_pos,
            cur_pos,
            rest_pos,
            vel,
            Instant::now() + Duration::from_millis(anim_win.get_delay()),
            None,
        );
        anim_win.finished = false;
    }

    fn update_animate_window(
        &self,
        anim_win: &mut AnimateWindow<T>,
        now: Instant,
        _screen_size: (i32, i32),
    ) -> bool {
        if anim_win.finished {
            return true;
        }
        if now < anim_win.start_time {
            return false;
        }
        let mut cur_pos = anim_win.cur_pos;
        let end_pos = anim_win.end_pos;
        let mut vel = anim_win.vel;
        cur_pos.y += vel.y as i32;
        if cur_pos.y > end_pos.y {
            cur_pos.y = end_pos.y;
            let win = &mut anim_win.window;
            let _ = win.set_position(cur_pos.x, cur_pos.y);
            anim_win.finished = true;
            return true;
        }
        {
            let win = &mut anim_win.window;
            let _ = win.set_position(cur_pos.x, cur_pos.y);
        }
        anim_win.cur_pos = cur_pos;
        if end_pos.y - cur_pos.y <= self.slow_down_threshold {
            vel.y *= self.slow_down_ratio;
        }
        if vel.y <= 1.0 {
            vel.y = 1.0;
        }
        anim_win.vel = vel;
        false
    }

    fn reverse_animate_window(
        &self,
        anim_win: &mut AnimateWindow<T>,
        now: Instant,
        _screen_size: (i32, i32),
    ) -> bool {
        if anim_win.finished {
            return true;
        }
        if now < anim_win.start_time {
            return false;
        }
        let mut cur_pos = anim_win.cur_pos;
        let start_pos = anim_win.start_pos;
        let mut vel = anim_win.vel;
        cur_pos.y += vel.y as i32;

        if cur_pos.y < start_pos.y {
            cur_pos.y = start_pos.y;
            anim_win.finished = true;
            let win = &mut anim_win.window;
            let _ = win.set_position(cur_pos.x, cur_pos.y);
            return true;
        }
        {
            let win = &mut anim_win.window;
            let _ = win.set_position(cur_pos.x, cur_pos.y);
        }
        anim_win.cur_pos = cur_pos;
        let end_pos = anim_win.end_pos;
        if end_pos.y - cur_pos.y <= self.slow_down_threshold {
            vel.y *= self.speed_up_ratio;
        } else {
            vel.y = -self.max_vel.y;
        }
        if vel.y < -self.max_vel.y {
            vel.y = -self.max_vel.y;
        }
        anim_win.vel = vel;
        false
    }
}
